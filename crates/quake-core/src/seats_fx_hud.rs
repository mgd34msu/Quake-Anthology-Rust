// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared pure engines for Split-Screen Seats, Classic Hotkey Isolation,
//! Native Q1/Q2/Q3 HUDs, Q2 `SCR_ExecuteLayoutString` & `cl_inv.c`,
//! Death Cameras, Viewmodel Bob, Pickups, Dlights, 3-Clip Q2 `r_explode`,
//! Eye-Only Underwater Audio / Q1 Leaf Ambients, and `.mdl`/`.md2` Monster Clips.
//!
//! Ground truth: `/home/buzzkill/Projects/qsrc` and `/home/buzzkill/Projects/quake-anthology-ts`.

use std::collections::HashMap;

/// Game family selector shared across HUD, camera, FX, audio, and model animation rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GameEditionFamily {
    Q1,
    Q2,
    Q3,
}

// ============================================================================
// 1. Split-Screen 1..4 Seat Viewport & Per-Seat Runtime State
// ============================================================================

/// Screen-space pixel viewport assigned to one local split-screen seat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeatViewport {
    pub seat_index: usize,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl SeatViewport {
    pub fn aspect(&self) -> f32 {
        (self.width.max(1) as f32) / (self.height.max(1) as f32)
    }
}

/// Computes `1..4` split-screen viewports matching authentic console/anthology layouts:
/// - `1` seat: full screen
/// - `2` seats: horizontal (top/bottom) or vertical (left/right) split
/// - `3..4` seats: quad viewports (top-left, top-right, bottom-left, bottom-right)
pub fn compute_split_viewports(
    seat_count: usize,
    screen_width: u32,
    screen_height: u32,
    vertical_two_player: bool,
) -> Vec<SeatViewport> {
    let w = screen_width.max(1);
    let h = screen_height.max(1);
    let seats = seat_count.clamp(1, 4);
    match seats {
        1 => vec![SeatViewport {
            seat_index: 0,
            x: 0,
            y: 0,
            width: w,
            height: h,
        }],
        2 if vertical_two_player => {
            let half_w = w / 2;
            vec![
                SeatViewport {
                    seat_index: 0,
                    x: 0,
                    y: 0,
                    width: half_w.max(1),
                    height: h,
                },
                SeatViewport {
                    seat_index: 1,
                    x: half_w,
                    y: 0,
                    width: (w - half_w).max(1),
                    height: h,
                },
            ]
        }
        2 => {
            let half_h = h / 2;
            vec![
                SeatViewport {
                    seat_index: 0,
                    x: 0,
                    y: 0,
                    width: w,
                    height: half_h.max(1),
                },
                SeatViewport {
                    seat_index: 1,
                    x: 0,
                    y: half_h,
                    width: w,
                    height: (h - half_h).max(1),
                },
            ]
        }
        3 | 4 => {
            let half_w = w / 2;
            let half_h = h / 2;
            let mut out = vec![
                SeatViewport {
                    seat_index: 0,
                    x: 0,
                    y: 0,
                    width: half_w.max(1),
                    height: half_h.max(1),
                },
                SeatViewport {
                    seat_index: 1,
                    x: half_w,
                    y: 0,
                    width: (w - half_w).max(1),
                    height: half_h.max(1),
                },
                SeatViewport {
                    seat_index: 2,
                    x: 0,
                    y: half_h,
                    width: half_w.max(1),
                    height: (h - half_h).max(1),
                },
            ];
            if seats == 4 {
                out.push(SeatViewport {
                    seat_index: 3,
                    x: half_w,
                    y: half_h,
                    width: (w - half_w).max(1),
                    height: (h - half_h).max(1),
                });
            }
            out
        }
        _ => unreachable!(),
    }
}

/// Independent per-seat camera, death-cam, blend, weapon viewmodel, crosshair & HUD snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct SeatRuntimeState {
    pub seat_index: usize,
    pub family: GameEditionFamily,
    pub is_qw: bool,
    pub is_rerelease: bool,
    pub position: [f32; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub roll_deg: f32,
    pub health: i32,
    pub armor: i32,
    pub dead: bool,
    pub dead_time: f32,
    pub respawn_ready: bool,
    pub active_weapon_slot: usize,
    pub crosshair_style: u8,
    pub blend_rgba: [f32; 4],
    pub show_viewmodel: bool,
    pub console_open: bool,
}

impl SeatRuntimeState {
    pub fn new(
        seat_index: usize,
        family: GameEditionFamily,
        is_qw: bool,
        is_rerelease: bool,
    ) -> Self {
        Self {
            seat_index,
            family,
            is_qw,
            is_rerelease,
            position: [0.0; 3],
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            roll_deg: 0.0,
            health: 100,
            armor: 0,
            dead: false,
            dead_time: 0.0,
            respawn_ready: false,
            active_weapon_slot: 1,
            crosshair_style: 1,
            blend_rgba: [0.0; 4],
            show_viewmodel: true,
            console_open: false,
        }
    }

    /// Updates death camera angles, viewmodel visibility, and respawn button wait.
    /// Returns `true` ONLY when the player is dead, past the respawn delay, AND pressed respawn.
    pub fn tick_death_state(&mut self, dt: f32, respawn_pressed: bool) -> bool {
        if self.health > 0 && !self.dead {
            self.dead = false;
            self.dead_time = 0.0;
            self.respawn_ready = false;
            self.show_viewmodel = true;
            return false;
        }
        let spec = death_camera_spec(self.family, self.is_qw);
        self.dead = true;
        self.dead_time += dt.max(0.0);
        self.roll_deg = spec.roll_deg;
        if spec.pitch_deg != 0.0 {
            self.pitch_deg = spec.pitch_deg;
        }
        self.show_viewmodel = !spec.hide_viewmodel;
        self.respawn_ready = self.dead_time >= spec.respawn_delay_secs;
        self.respawn_ready && (!spec.wait_for_button || respawn_pressed)
    }
}

// ============================================================================
// 2. Classic Input Isolation (Q / F / G / N Modern Hotkeys)
// ============================================================================

/// Modern/Rerelease convenience hotkeys that MUST NOT trigger implicitly in Classic presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModernHotkey {
    /// `Q` weapon wheel
    WeaponWheel,
    /// `F` quick melee / grapple / flashlight
    QuickActionF,
    /// `G` quick grenade throw
    QuickGrenade,
    /// `N` compass / POI nav pulse
    CompassPoi,
}

/// Returns `true` when `product_id` represents a Classic edition preset where
/// modern convenience hotkeys (`Q`/`F`/`G`/`N`) must remain disabled unless explicitly bound.
pub fn is_classic_product_preset(product_id: &str, is_rerelease: bool) -> bool {
    if is_rerelease {
        return false;
    }
    let lower = product_id.to_ascii_lowercase();
    if lower.contains("rerelease")
        || lower.contains("modern")
        || lower.contains("mg1")
        || lower.contains("mg2")
        || lower.contains("mg3")
    {
        return false;
    }
    true
}

/// Enforces strict Classic hotkey isolation:
/// - In Classic presets, `Q`, `F`, `G`, `N` NEVER trigger modern overlays/abilities
///   unless `explicitly_bound` is true.
/// - In Rerelease/Modern presets, they are allowed.
pub fn is_modern_hotkey_allowed(
    product_id: &str,
    is_rerelease: bool,
    _hotkey: ModernHotkey,
    explicitly_bound: bool,
) -> bool {
    if explicitly_bound {
        return true;
    }
    !is_classic_product_preset(product_id, is_rerelease)
}

// ============================================================================
// 3. Q1 / Hipnotic / Rogue sbar.c & SCR_DrawFinale & Intermission Lockout
// ============================================================================

/// Classic Quake 1 status bar layout variant (`WinQuake/sbar.c`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1SbarVariant {
    Standard,
    Hipnotic,
    Rogue,
}

/// Authentic `WinQuake/sbar.c` status bar icon placement in 320x200 virtual coords.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q1SbarIconSpec {
    pub pic_name: &'static str,
    pub x: i32,
    pub y_offset: i32,
    pub item_bit: u32,
}

// WinQuake `quakedef.h` / `sbar.c` bitflags
pub const HIT_PROXIMITY_GUN_BIT: u32 = 16;
pub const HIT_MJOLNIR_BIT: u32 = 7;
pub const HIT_LASER_CANNON_BIT: u32 = 23;
pub const HIT_WETSUIT: u32 = 1 << 25;
pub const HIT_EMPATHY_SHIELDS: u32 = 1 << 26;
pub const RIT_LAVA_NAILGUN: u32 = 1 << 12;
pub const RIT_LAVA_SUPER_NAILGUN: u32 = 1 << 13;
pub const RIT_MULTI_GRENADE: u32 = 1 << 14;
pub const RIT_MULTI_ROCKET: u32 = 1 << 15;
pub const RIT_PLASMA_GUN: u32 = 1 << 16;
pub const RIT_LAVA_NAILS: u32 = 1 << 8;
pub const RIT_PLASMA_AMMO: u32 = 1 << 9;
pub const RIT_MULTI_ROCKETS: u32 = 1 << 10;
pub const RIT_SHIELD: u32 = 1 << 11;
pub const RIT_ANTIGRAV: u32 = 1 << 12;

/// Returns authentic `sbar.c` expansion weapon/powerup icon placements.
pub fn q1_sbar_expansion_icons(variant: Q1SbarVariant) -> Vec<Q1SbarIconSpec> {
    match variant {
        Q1SbarVariant::Standard => Vec::new(),
        Q1SbarVariant::Hipnotic => vec![
            // Hipnotic `sbar.c`: Proximity gun at x=96 (shared with GL), Laser at 176, Mjolnir at 200
            Q1SbarIconSpec {
                pic_name: "inv_prox",
                x: 96,
                y_offset: -16,
                item_bit: 1 << HIT_PROXIMITY_GUN_BIT,
            },
            Q1SbarIconSpec {
                pic_name: "inv_laser",
                x: 176,
                y_offset: -16,
                item_bit: 1 << HIT_LASER_CANNON_BIT,
            },
            Q1SbarIconSpec {
                pic_name: "inv_mjolnir",
                x: 200,
                y_offset: -16,
                item_bit: 1 << HIT_MJOLNIR_BIT,
            },
            // Relocated keys on Hipnotic sbar: (209, 3) & (209, 12)
            Q1SbarIconSpec {
                pic_name: "sb_key1",
                x: 209,
                y_offset: 3,
                item_bit: 1 << 17,
            },
            Q1SbarIconSpec {
                pic_name: "sb_key2",
                x: 209,
                y_offset: 12,
                item_bit: 1 << 18,
            },
            // Wetsuit & Empathy shields at x=288 & x=304 (sigil slots)
            Q1SbarIconSpec {
                pic_name: "sb_wsuit",
                x: 288,
                y_offset: -16,
                item_bit: HIT_WETSUIT,
            },
            Q1SbarIconSpec {
                pic_name: "sb_eshld",
                x: 304,
                y_offset: -16,
                item_bit: HIT_EMPATHY_SHIELDS,
            },
        ],
        Q1SbarVariant::Rogue => vec![
            // Rogue `sbar.c`: r_lava..r_plasma at (i+2)*24 = 48, 72, 96, 120, 144
            Q1SbarIconSpec {
                pic_name: "r_lava",
                x: 48,
                y_offset: -16,
                item_bit: RIT_LAVA_NAILGUN,
            },
            Q1SbarIconSpec {
                pic_name: "r_superlava",
                x: 72,
                y_offset: -16,
                item_bit: RIT_LAVA_SUPER_NAILGUN,
            },
            Q1SbarIconSpec {
                pic_name: "r_gren",
                x: 96,
                y_offset: -16,
                item_bit: RIT_MULTI_GRENADE,
            },
            Q1SbarIconSpec {
                pic_name: "r_multirock",
                x: 120,
                y_offset: -16,
                item_bit: RIT_MULTI_ROCKET,
            },
            Q1SbarIconSpec {
                pic_name: "r_plasma",
                x: 144,
                y_offset: -16,
                item_bit: RIT_PLASMA_GUN,
            },
            // Rogue Shield & Anti-Grav Belt at x=288 & x=304
            Q1SbarIconSpec {
                pic_name: "r_shield1",
                x: 288,
                y_offset: -16,
                item_bit: RIT_SHIELD,
            },
            Q1SbarIconSpec {
                pic_name: "r_agrav1",
                x: 304,
                y_offset: -16,
                item_bit: RIT_ANTIGRAV,
            },
        ],
    }
}

/// Authentic `WinQuake/client.qc` intermission button lockout (`intermission_exittime = time + 2`).
pub const Q1_INTERMISSION_LOCKOUT_SECS: f32 = 2.0;

/// Returns `true` when the player may dismiss the intermission screen via button press.
pub fn can_dismiss_intermission(elapsed_secs: f32) -> bool {
    elapsed_secs >= Q1_INTERMISSION_LOCKOUT_SECS
}

/// Classic Q1 has no par times (`0`/`None` hidden); Rerelease & Q2 display par when `par_secs > 0`.
pub fn should_show_par_time(
    family: GameEditionFamily,
    is_rerelease: bool,
    par_secs: Option<f32>,
) -> bool {
    let Some(secs) = par_secs else {
        return false;
    };
    if secs <= 0.0 {
        return false;
    }
    match family {
        GameEditionFamily::Q1 => is_rerelease,
        GameEditionFamily::Q2 => true,
        GameEditionFamily::Q3 => false,
    }
}

/// Classic Q1/Q2/Q3 `SCR_CenterPrint` renders text immediately with no typewriter/fade bleed.
/// Rerelease profiles may enable typewriter/fade presentation.
pub fn centerprint_is_instant(is_rerelease: bool) -> bool {
    !is_rerelease
}

/// Authentic verbatim `SCR_DrawFinale` episode finale texts from `quake/progs106/client.qc`,
/// `quake/progs106/oldone.qc`, `quake/Mission Packs/quake-mp1/CLIENT.QC`,
/// `quake/Mission Packs/quake-mp2/CLIENT.QC`, and `quake/Mission Packs/quake-mp2/ENDING.QC`.
pub fn q1_finale_text(map_stem: &str, sigils: u32) -> Option<&'static str> {
    let lower = map_stem.to_ascii_lowercase();
    match lower.as_str() {
        "e1m7" => Some(
            "As the corpse of the monstrous entity\n\
             Chthon sinks back into the lava whence\n\
             it rose, you grip the Rune of Earth\n\
             Magic tightly. Now that you have\n\
             conquered the Dimension of the Doomed,\n\
             realm of Earth Magic, you are ready to\n\
             complete your task. A Rune of magic\n\
             power lies at the end of each haunted\n\
             land of Quake. Go forth, seek the\n\
             totality of the four Runes!",
        ),
        "e2m6" => Some(
            "The Rune of Black Magic throbs evilly in\n\
             your hand and whispers dark thoughts\n\
             into your brain. You learn the inmost\n\
             lore of the Hell-Mother; Shub-Niggurath!\n\
             You now know that she is behind all the\n\
             terrible plotting which has led to so\n\
             much death and horror. But she is not\n\
             inviolate! Armed with this Rune, you\n\
             realize that once all four Runes are\n\
             combined, the gate to Shub-Niggurath's\n\
             Pit will open, and you can face the\n\
             Witch-Goddess herself in her frightful\n\
             otherworld cathedral.",
        ),
        "e3m6" => Some(
            "The charred viscera of diabolic horrors\n\
             bubble viscously as you seize the Rune\n\
             of Hell Magic. Its heat scorches your\n\
             hand, and its terrible secrets blight\n\
             your mind. Gathering the shreds of your\n\
             courage, you shake the devil's shackles\n\
             from your soul, and become ever more\n\
             hard and determined to destroy the\n\
             hideous creatures whose mere existence\n\
             threatens the souls and psyches of all\n\
             the population of Earth.",
        ),
        "e4m7" => {
            if (sigils & 0x0F) == 0x0F {
                Some(
                    "Now, you have all four Runes. You sense\n\
                     tremendous invisible forces moving to\n\
                     unseal ancient barriers. Shub-Niggurath\n\
                     had hoped to use the Runes Herself to\n\
                     clear off the Earth, but now instead,\n\
                     you will use them to enter her home and\n\
                     confront her as an avatar of avenging\n\
                     Earth-life. If you defeat her, you will\n\
                     be remembered forever as the savior of\n\
                     the planet. If she conquers, it will be\n\
                     as if you had never been born.",
                )
            } else {
                Some(
                    "Despite the awful might of the Elder\n\
                     World, you have achieved the Rune of\n\
                     Elder Magic, capstone of all types of\n\
                     arcane wisdom. Beyond good and evil,\n\
                     beyond life and death, the Rune\n\
                     pulsates, heavy with import. Patient and\n\
                     potent, the Elder Being Shub-Niggurath\n\
                     weaves her dire plans to clear off all\n\
                     life from the Earth, and bring her own\n\
                     foul offspring to our world! For all the\n\
                     dwellers in these nightmare dimensions\n\
                     are her descendants! Once all Runes of\n\
                     magic power are united, the energy\n\
                     behind them will blast open the Gateway\n\
                     to Shub-Niggurath, and you can travel\n\
                     there to foil the Hell-Mother's plots\n\
                     in person.",
                )
            }
        }
        "end" => Some(
            "Congratulations and well done! You have\n\
             beaten the hideous Shub-Niggurath, and\n\
             her hundreds of ugly changelings and\n\
             monsters. You have proven that your\n\
             skill and your cunning are greater than\n\
             all the powers of Quake. You are the\n\
             master now. Id Software salutes you.",
        ),
        // Hipnotic (Scourge of Armagon) — `quake/Mission Packs/quake-mp1/CLIENT.QC:250,285,322`
        "hip1m4" => Some(
            "Deep within the bowels of the\n\
             Research Facility, you discover the\n\
             passage that the followers of Quake\n\
             have used to enter our world.\n\
             The bastards used some type of\n\
             gigantic teleporter to overload\n\
             one of our own slipgates!  As long as\n\
             this portal exists, Earth will never\n\
             be safe from Quake's cruel minions.",
        ),
        "hip2m5" => Some(
            "After destroying the power generator,\n\
             you pass beyond the gate of Mortum's\n\
             Keep.  A wave of nausea suddenly flows\n\
             over you and you find yourself cast\n\
             out into a liquid void.  You float\n\
             lifelessly, yet aware, in a lavender\n\
             sea of energy.",
        ),
        "hipend" | "hip3m4" => Some(
            "After the last echoes of Armagon's\n\
             death yell fade away, you breathe a\n\
             heavy sigh of relief.  With the loss\n\
             of his magic, Armagon's fortress\n\
             begins to collapse.  The rift he\n\
             created to send his grisly troops\n\
             through time slowly closes and seals\n\
             itself forever.  In the chaos that\n\
             ensues, a wall collapses, revealing\n\
             one remaining time portal.  With your\n\
             chances to escape rapidly growing\n\
             slim, you race for the portal,\n\
             mindless of your destination.  In a\n\
             flash of light, you find yourself\n\
             back at Command HQ, safe and sound.",
        ),
        // Rogue (Dissolution of Eternity) — `quake-mp2/CLIENT.QC:270` & `ENDING.QC:230`
        "r1m7" => Some(
            "Victory! The Overlord's mangled\n\
             remains are the evidence.  His evil\n\
             Wrath army?  Cast out to wander\n\
             aimlessly throughout time.\n\n\
             As the Slipgate fog surrounds you,\n\
             thoughts rage into your consciousness:\n\
             Has Quake's oppressive reign ended?\n\
             Is it Salvation, or Damnation, which\n\
             waits beyond the Vortex?\n\n\
             Another thought, not quite your own,\n\
             razors through the haze.  \"Forgiveness\n\
             can yet be granted; Our Master remains\n\
             to absolve your sins against his Chosen.\n\
             Fall down upon your knees-pray for\n\
             Quake's mercy.\"",
        ),
        "r2m8" => Some(
            "\nFinally, Quake's Temporal Teleporter\n\
             yields to your assault. A high\n\
             pitched scream emits from the\n\
             devastated device as stressed steel\n\
             blasts outward to rock the cavern.\n\
             The machine is devoured by molten lava.\n\n\
             The ground shudders as reality shifts\n\
             back to its predestined path.\n\n\
             You run to enter the charged time pod,\n\
             scrambling in as the chamber closes.\n\
             Your consciousness fades as you realize\n\
             you have halted Quake's plans for...\n\n\
             The Dissolution of Eternity.",
        ),
        _ => None,
    }
}

/// `WinQuake/screen.c` `SCR_DrawFinale` typewriter progression (`10` chars/sec).
pub fn finale_visible_prefix(text: &str, elapsed_secs: f32) -> &str {
    let chars_to_show = ((elapsed_secs.max(0.0) * 10.0).floor() as usize).min(text.chars().count());
    match text.char_indices().nth(chars_to_show) {
        Some((byte_idx, _)) => &text[..byte_idx],
        None => text,
    }
}

// ============================================================================
// 4. Q2 SCR_ExecuteLayoutString & cl_inv.c Inventory
// ============================================================================

/// Draw operations emitted by [`execute_q2_layout_string`] (`qsrc/quake-2/client/cl_scrn.c`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Q2LayoutOp {
    Pic {
        x: i32,
        y: i32,
        name: String,
    },
    Num {
        x: i32,
        y: i32,
        width: usize,
        value: i32,
        color: u8,
    },
    Text {
        x: i32,
        y: i32,
        text: String,
        alt_color: bool,
        centered: bool,
    },
    ClientBlock {
        x: i32,
        y: i32,
        client_index: usize,
        name: String,
        score: i32,
        ping: i32,
        time: i32,
    },
    CtfBlock {
        x: i32,
        y: i32,
        client_index: usize,
        name: String,
        score: i32,
        ping: i32,
    },
}

/// Tokenizes a Q2 layout string (respecting quoted tokens like `"hello world"`).
fn tokenize_q2_layout(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = input.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_ascii_whitespace() {
            chars.next();
            continue;
        }
        if ch == '"' {
            chars.next();
            let mut s = String::new();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                s.push(c);
            }
            tokens.push(s);
        } else {
            let mut s = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_ascii_whitespace() {
                    break;
                }
                s.push(c);
                chars.next();
            }
            tokens.push(s);
        }
    }
    tokens
}

/// Authentic Quake II `SCR_ExecuteLayoutString` interpreter (`cl_scrn.c:940-1235`).
///
/// Supports `xv`, `yv`, `xl`, `xr`, `yt`, `yb`, `pic`, `picn`, `num`, `hnum`, `anum`,
/// `rnum`, `stat_string`, `cstring`, `cstring2`, `string`, `string2`, `if`, `endif`,
/// `client`, and `ctf`.
pub fn execute_q2_layout_string(
    layout: &str,
    screen_w: i32,
    screen_h: i32,
    stats: &[i16; 32],
    configstrings: &HashMap<usize, String>,
    client_names: &[String],
) -> Vec<Q2LayoutOp> {
    const CS_IMAGES: usize = 544;
    const STAT_HEALTH: usize = 1;
    const STAT_AMMO: usize = 3;
    const STAT_ARMOR: usize = 5;

    let tokens = tokenize_q2_layout(layout);
    let mut ops = Vec::new();
    let mut x = 0i32;
    let mut y = 0i32;
    let mut i = 0usize;

    let parse_i32 =
        |tok: Option<&String>| -> i32 { tok.and_then(|s| s.parse::<i32>().ok()).unwrap_or(0) };

    while i < tokens.len() {
        let cmd = tokens[i].as_str();
        i += 1;
        match cmd {
            "xl" => {
                x = parse_i32(tokens.get(i));
                i += 1;
            }
            "xr" => {
                x = screen_w + parse_i32(tokens.get(i));
                i += 1;
            }
            "xv" => {
                x = screen_w / 2 - 160 + parse_i32(tokens.get(i));
                i += 1;
            }
            "yt" => {
                y = parse_i32(tokens.get(i));
                i += 1;
            }
            "yb" => {
                y = screen_h + parse_i32(tokens.get(i));
                i += 1;
            }
            "yv" => {
                y = screen_h / 2 - 120 + parse_i32(tokens.get(i));
                i += 1;
            }
            "pic" => {
                let stat_idx = parse_i32(tokens.get(i)).clamp(0, 31) as usize;
                i += 1;
                let image_idx = stats[stat_idx].max(0) as usize;
                if let Some(name) = configstrings.get(&(CS_IMAGES + image_idx)) {
                    if !name.is_empty() {
                        ops.push(Q2LayoutOp::Pic {
                            x,
                            y,
                            name: name.clone(),
                        });
                    }
                }
            }
            "picn" => {
                if let Some(name) = tokens.get(i) {
                    ops.push(Q2LayoutOp::Pic {
                        x,
                        y,
                        name: name.clone(),
                    });
                }
                i += 1;
            }
            "num" => {
                let width = parse_i32(tokens.get(i)).max(1) as usize;
                let stat_idx = parse_i32(tokens.get(i + 1)).clamp(0, 31) as usize;
                i += 2;
                ops.push(Q2LayoutOp::Num {
                    x,
                    y,
                    width,
                    value: stats[stat_idx] as i32,
                    color: 0,
                });
            }
            "hnum" => {
                let value = stats[STAT_HEALTH] as i32;
                let color = if value > 25 { 0 } else { 1 };
                ops.push(Q2LayoutOp::Num {
                    x,
                    y,
                    width: 3,
                    value,
                    color,
                });
            }
            "anum" => {
                let value = stats[STAT_AMMO] as i32;
                let color = if value > 5 { 0 } else { 1 };
                ops.push(Q2LayoutOp::Num {
                    x,
                    y,
                    width: 3,
                    value,
                    color,
                });
            }
            "rnum" => {
                let value = stats[STAT_ARMOR] as i32;
                ops.push(Q2LayoutOp::Num {
                    x,
                    y,
                    width: 3,
                    value,
                    color: 0,
                });
            }
            "stat_string" => {
                let stat_idx = parse_i32(tokens.get(i)).clamp(0, 31) as usize;
                i += 1;
                let cs_idx = stats[stat_idx].max(0) as usize;
                if let Some(text) = configstrings.get(&cs_idx) {
                    ops.push(Q2LayoutOp::Text {
                        x,
                        y,
                        text: text.clone(),
                        alt_color: false,
                        centered: false,
                    });
                }
            }
            "cstring" | "cstring2" => {
                let alt_color = cmd == "cstring2";
                if let Some(text) = tokens.get(i) {
                    let draw_x = x + 160 - (text.len() as i32 * 4);
                    ops.push(Q2LayoutOp::Text {
                        x: draw_x,
                        y,
                        text: text.clone(),
                        alt_color,
                        centered: true,
                    });
                }
                i += 1;
            }
            "string" | "string2" => {
                let alt_color = cmd == "string2";
                if let Some(text) = tokens.get(i) {
                    ops.push(Q2LayoutOp::Text {
                        x,
                        y,
                        text: text.clone(),
                        alt_color,
                        centered: false,
                    });
                }
                i += 1;
            }
            "if" => {
                let stat_idx = parse_i32(tokens.get(i)).clamp(0, 31) as usize;
                i += 1;
                if stats[stat_idx] == 0 {
                    while i < tokens.len() {
                        let skip = tokens[i].as_str();
                        i += 1;
                        if skip == "endif" {
                            break;
                        }
                    }
                }
            }
            "endif" => {}
            "client" => {
                let cx = screen_w / 2 - 160 + parse_i32(tokens.get(i));
                let cy = screen_h / 2 - 120 + parse_i32(tokens.get(i + 1));
                let client_index = parse_i32(tokens.get(i + 2)).max(0) as usize;
                let score = parse_i32(tokens.get(i + 3));
                let ping = parse_i32(tokens.get(i + 4));
                let time = parse_i32(tokens.get(i + 5));
                i += 6;
                let name = client_names
                    .get(client_index)
                    .cloned()
                    .unwrap_or_else(|| format!("Player {}", client_index + 1));
                ops.push(Q2LayoutOp::ClientBlock {
                    x: cx,
                    y: cy,
                    client_index,
                    name,
                    score,
                    ping,
                    time,
                });
            }
            "ctf" => {
                let cx = screen_w / 2 - 160 + parse_i32(tokens.get(i));
                let cy = screen_h / 2 - 120 + parse_i32(tokens.get(i + 1));
                let client_index = parse_i32(tokens.get(i + 2)).max(0) as usize;
                let score = parse_i32(tokens.get(i + 3));
                let ping = parse_i32(tokens.get(i + 4));
                i += 5;
                let name = client_names
                    .get(client_index)
                    .cloned()
                    .unwrap_or_else(|| format!("Player {}", client_index + 1));
                ops.push(Q2LayoutOp::CtfBlock {
                    x: cx,
                    y: cy,
                    client_index,
                    name,
                    score,
                    ping,
                });
            }
            _ => {}
        }
    }
    ops
}

/// Authentic Quake II `cl_inv.c` toggleable item inventory (`inven`, `invnext`, `invprev`, `invuse`, `invdrop`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2InventoryEntry {
    pub name: String,
    pub count: i32,
    pub usable: bool,
    pub droppable: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Q2InventoryState {
    pub open: bool,
    pub selected: usize,
    pub items: Vec<Q2InventoryEntry>,
    pub visible_rows: usize,
}

impl Q2InventoryState {
    pub fn new(is_rerelease: bool) -> Self {
        Self {
            open: false,
            selected: 0,
            items: Vec::new(),
            // Classic Q2 `cl_inv.c` `DISPLAY_ITEMS = 17`; Rerelease uses 19 rows
            visible_rows: if is_rerelease { 19 } else { 17 },
        }
    }

    pub fn toggle_inven(&mut self) {
        self.open = !self.open;
        if self.selected >= self.items.len() && !self.items.is_empty() {
            self.selected = 0;
        }
    }

    pub fn inv_next(&mut self) {
        if self.items.is_empty() {
            return;
        }
        let len = self.items.len();
        for step in 1..=len {
            let idx = (self.selected + step) % len;
            if self.items[idx].count > 0 {
                self.selected = idx;
                return;
            }
        }
    }

    pub fn inv_prev(&mut self) {
        if self.items.is_empty() {
            return;
        }
        let len = self.items.len();
        for step in 1..=len {
            let idx = (self.selected + len - step) % len;
            if self.items[idx].count > 0 {
                self.selected = idx;
                return;
            }
        }
    }

    /// Consumes 1 unit of the selected usable item and returns its name.
    pub fn inv_use(&mut self) -> Option<String> {
        let item = self.items.get_mut(self.selected)?;
        if item.count > 0 && item.usable {
            item.count -= 1;
            return Some(item.name.clone());
        }
        None
    }

    /// Drops 1 unit of the selected droppable item and returns its name.
    pub fn inv_drop(&mut self) -> Option<String> {
        let item = self.items.get_mut(self.selected)?;
        if item.count > 0 && item.droppable {
            item.count -= 1;
            return Some(item.name.clone());
        }
        None
    }
}

// ============================================================================
// 5. Q3 + Team Arena Authentic HUD Asset Paths, Scorebox & TA Counters
// ============================================================================

/// Exact `pak0.pk3` medal icon paths (`cg_draw.c` / `cg_main.c`).
pub const Q3_MEDAL_PATHS: [&str; 6] = [
    "menu/medals/medal_impressive.tga",
    "menu/medals/medal_excellent.tga",
    "menu/medals/medal_gauntlet.tga",
    "menu/medals/medal_defend.tga",
    "menu/medals/medal_assist.tga",
    "menu/medals/medal_capture.tga",
];

/// Exact `pak0.pk3` powerup HUD icon paths.
pub const Q3_POWERUP_PATHS: [&str; 6] = [
    "icons/quad.tga",
    "icons/envirosuit.tga",
    "icons/haste.tga",
    "icons/invis.tga",
    "icons/regen.tga",
    "icons/flight.tga",
];

/// Exact `pak0.pk3` 10 crosshair textures (`gfx/2d/crosshaira.tga..crosshairj.tga`).
pub const Q3_CROSSHAIR_PATHS: [&str; 10] = [
    "gfx/2d/crosshaira.tga",
    "gfx/2d/crosshairb.tga",
    "gfx/2d/crosshairc.tga",
    "gfx/2d/crosshaird.tga",
    "gfx/2d/crosshaire.tga",
    "gfx/2d/crosshairf.tga",
    "gfx/2d/crosshairg.tga",
    "gfx/2d/crosshairh.tga",
    "gfx/2d/crosshairi.tga",
    "gfx/2d/crosshairj.tga",
];

/// Exact `pak0.pk3` CTF flag status icons (`iconf_red1..3`, `iconf_blu1..3`, `iconf_neutral1`).
pub const Q3_FLAG_RED_PATHS: [&str; 3] = [
    "icons/iconf_red1.tga",
    "icons/iconf_red2.tga",
    "icons/iconf_red3.tga",
];

pub const Q3_FLAG_BLUE_PATHS: [&str; 3] = [
    "icons/iconf_blu1.tga",
    "icons/iconf_blu2.tga",
    "icons/iconf_blu3.tga",
];

pub const Q3_FLAG_NEUTRAL_PATH: &str = "icons/iconf_neutral1.tga";

/// Exact `pak0.pk3` + `missionpack` holdable item icons.
pub const Q3_HOLDABLE_PATHS: [&str; 5] = [
    "icons/teleporter.tga",
    "icons/medkit.tga",
    "icons/kamikaze.tga",
    "icons/portal.tga",
    "icons/invulnerability.tga",
];

/// Exact Team Arena persistent rune icons (`PW_SCOUT`/`PW_GUARD`/`PW_DOUBLER`/`PW_AMMOREGEN`).
pub const Q3_TA_RUNE_PATHS: [&str; 4] = [
    "icons/scout.tga",
    "icons/guard.tga",
    "icons/doubler.tga",
    "icons/ammo_regen.tga",
];

/// Exact Team Arena weapon & ammo icon paths (fixes `stage1b` broken paths!).
pub const Q3_TA_WEAPON_ICON_PATHS: [&str; 4] = [
    "icons/iconw_nailgun.tga",
    "icons/iconw_proxlauncher.tga",
    "icons/iconw_chaingun.tga",
    "icons/iconw_grapple.tga",
];

pub const Q3_TA_AMMO_ICON_PATHS: [&str; 3] = [
    "icons/icona_nailgun.tga",
    "icons/icona_proxlauncher.tga",
    "icons/icona_chaingun.tga",
];

/// Authentic Q3 `WEAPON_SELECT_TIME = 1400` ms (`cg_weapons.c`).
pub const Q3_WEAPON_SELECT_DURATION_SECS: f32 = 1.4;

/// Authentic Q3 `CG_DrawScores` FFA two-box bottom-right score widget (`cg_draw.c`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3FfaScoreBox {
    pub primary_score: i32,
    pub secondary_score: i32,
    pub player_is_first: bool,
    pub show_frag_limit: bool,
    pub frag_limit: i32,
}

pub fn q3_ffa_scorebox(my_score: i32, score1: i32, score2: i32, frag_limit: i32) -> Q3FfaScoreBox {
    let player_is_first = my_score >= score1;
    let (primary_score, secondary_score) = if player_is_first {
        (my_score, score2)
    } else {
        (score1, my_score)
    };
    Q3FfaScoreBox {
        primary_score,
        secondary_score,
        player_is_first,
        show_frag_limit: frag_limit > 0,
        frag_limit: frag_limit.max(0),
    }
}

/// Team Arena Overload (Obelisk) and Harvester HUD counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Q3TeamArenaHudCounters {
    pub red_obelisk_health: i32,
    pub blue_obelisk_health: i32,
    pub red_skulls: i32,
    pub blue_skulls: i32,
    pub carried_skulls: i32,
    pub active_ta_rune: Option<u8>,
    pub active_holdable: Option<u8>,
}

// ============================================================================
// 6. Death Camera, Viewmodel Bob, Pickups, Dlights, 3-Clip Q2 r_explode
// ============================================================================

/// Per-edition death camera specification (`view.c`, `cl_view.c`, `cg_view.c`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeathCameraSpec {
    pub view_height: f32,
    pub roll_deg: f32,
    pub pitch_deg: f32,
    pub hide_viewmodel: bool,
    pub wait_for_button: bool,
    pub respawn_delay_secs: f32,
}

pub fn death_camera_spec(family: GameEditionFamily, _is_qw: bool) -> DeathCameraSpec {
    match family {
        // Both NetQuake (`progs106/player.qc:539`) and QuakeWorld (`QW/progs/player.qc:590`)
        // set `self.view_ofs = '0 0 -8'` with `80 deg` roll (`view.c`).
        GameEditionFamily::Q1 => DeathCameraSpec {
            view_height: -8.0,
            roll_deg: 80.0,
            pitch_deg: 0.0,
            hide_viewmodel: true,
            wait_for_button: true,
            respawn_delay_secs: 1.0,
        },
        GameEditionFamily::Q2 => DeathCameraSpec {
            view_height: -2.0,
            roll_deg: 40.0,
            pitch_deg: -15.0,
            hide_viewmodel: true,
            wait_for_button: true,
            respawn_delay_secs: 1.0,
        },
        GameEditionFamily::Q3 => DeathCameraSpec {
            view_height: -16.0,
            roll_deg: 40.0,
            pitch_deg: -15.0,
            hide_viewmodel: true,
            wait_for_button: true,
            respawn_delay_secs: 1.7,
        },
    }
}

/// WinQuake `V_CalcRefdef` weapon viewmodel bob: `forward * (bob * 0.4) + up * z_ofs` (`view.c`).
pub fn q1_viewmodel_bob_offset(bob: f32, viewsize: i32) -> (f32, f32) {
    let forward_ofs = bob * 0.4;
    let z_ofs = match viewsize {
        110 => 1.0,
        100 => 2.0,
        90 => 1.0,
        80 => 0.5,
        _ => 0.0,
    };
    (forward_ofs, z_ofs)
}

/// Quake II `P_WorldEffects` / `SV_CalcGunOffset` rotational gunangles `[pitch, yaw, roll]`.
pub fn q2_viewmodel_gunangles(xyspeed: f32, bobfracsin: f32, bobcycle: i32) -> [f32; 3] {
    let clamped = xyspeed.min(300.0);
    let sign = if (bobcycle & 1) != 0 { -1.0 } else { 1.0 };
    let pitch = clamped * 0.002 * bobfracsin;
    let yaw = clamped * 0.004 * bobfracsin * sign;
    let roll = clamped * 0.005 * bobfracsin * sign;
    [pitch, yaw, roll]
}

/// Quake II `RF_MINLIGHT | RF_DEPTHHACK | RF_WEAPONMODEL` = `1 | 4 | 16 = 21`.
pub const Q2_WEAPON_ENTITY_FLAGS: u32 = 1 | 4 | 16;

/// Quake II `hand` cvar mode (`0` right, `1` left-handed mirror, `2` center/hidden).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2HandMode {
    Right,
    LeftMirror,
    CenterHidden,
}

pub fn q2_hand_mode(hand_cvar: i32) -> Q2HandMode {
    match hand_cvar {
        1 => Q2HandMode::LeftMirror,
        2 => Q2HandMode::CenterHidden,
        _ => Q2HandMode::Right,
    }
}

/// Single-pass `WinQuake/view.c` `V_CalcBlend` priority (`else if` chain — never double-stacked!).
pub fn q1_v_calc_blend(
    quad_active: bool,
    suit_active: bool,
    invis_active: bool,
    invuln_active: bool,
    damage_blend: [f32; 4],
    bonus_flash: f32,
) -> [f32; 4] {
    let mut r = 0.0f32;
    let mut g = 0.0f32;
    let mut b = 0.0f32;
    let mut a = 0.0f32;

    let mut blend_in = |cr: f32, cg: f32, cb: f32, ca: f32| {
        if ca <= 0.0 {
            return;
        }
        let a2 = a + (1.0 - a) * ca;
        let a3 = a / a2.max(1e-6);
        r = r * a3 + cr * (1.0 - a3);
        g = g * a3 + cg * (1.0 - a3);
        b = b * a3 + cb * (1.0 - a3);
        a = a2;
    };

    if damage_blend[3] > 0.0 {
        blend_in(
            damage_blend[0],
            damage_blend[1],
            damage_blend[2],
            damage_blend[3],
        );
    }
    if bonus_flash > 0.0 {
        blend_in(0.84, 0.73, 0.24, (bonus_flash * 0.2).min(0.25));
    }
    // Single `else if` powerup priority from WinQuake `V_CalcPowerupCshift`
    if quad_active {
        blend_in(0.0, 0.0, 1.0, 30.0 / 255.0);
    } else if suit_active {
        blend_in(0.0, 1.0, 0.0, 20.0 / 255.0);
    } else if invis_active {
        blend_in(0.39, 0.39, 0.39, 100.0 / 255.0);
    } else if invuln_active {
        blend_in(1.0, 1.0, 0.0, 30.0 / 255.0);
    }
    [r, g, b, a.clamp(0.0, 0.85)]
}

/// Pickup bob & rotation motion (`Q1`/`Q2`: `z_lift = 0.0`, `100 deg/s` only when `EF_ROTATE`;
/// `Q3`: `4.0 + 4.0 * cos(...)` bob + `175.78125 deg/s` yaw).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PickupMotion {
    pub z_lift: f32,
    pub yaw_deg: f32,
}

pub fn pickup_motion(
    family: GameEditionFamily,
    ef_rotate: bool,
    time_secs: f32,
    entity_seed: usize,
) -> PickupMotion {
    match family {
        GameEditionFamily::Q1 | GameEditionFamily::Q2 => PickupMotion {
            z_lift: 0.0,
            yaw_deg: if ef_rotate {
                (time_secs * 100.0).rem_euclid(360.0)
            } else {
                0.0
            },
        },
        GameEditionFamily::Q3 => {
            let phase = time_secs * 4.0 + (entity_seed as f32) * 0.5;
            PickupMotion {
                z_lift: 4.0 + 4.0 * phase.cos(),
                yaw_deg: (time_secs * 175.78125).rem_euclid(360.0),
            }
        }
    }
}

/// Projectile kind for exact `../qsrc` dynamic light radius lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectileDlightKind {
    Grenade,
    SpikeOrNail,
    Rocket,
    Q2Blaster,
    Q3Plasma,
    Q3Bfg,
    Q1Laser,
    Q2Hyperblaster,
}

/// Authentic `../qsrc` dynamic light radius per projectile type:
/// - `0.0` on grenades (Q1/Q2/Q3), Q1 spikes/nails, Q3 plasma & BFG
/// - `200.0` on Q2 blaster (`EF_BLASTER`) & Q1/Q2/Q3 rockets
pub fn projectile_dlight_radius(family: GameEditionFamily, kind: ProjectileDlightKind) -> f32 {
    match kind {
        ProjectileDlightKind::Grenade => 0.0,
        ProjectileDlightKind::SpikeOrNail => 0.0,
        ProjectileDlightKind::Q3Plasma | ProjectileDlightKind::Q3Bfg => 0.0,
        ProjectileDlightKind::Q2Blaster => {
            if family == GameEditionFamily::Q2 {
                200.0
            } else {
                0.0
            }
        }
        ProjectileDlightKind::Q2Hyperblaster => {
            if family == GameEditionFamily::Q2 {
                200.0
            } else {
                0.0
            }
        }
        ProjectileDlightKind::Rocket => 200.0,
        ProjectileDlightKind::Q1Laser => 0.0,
    }
}

/// Authentic Quake II `cl_tent.c` 3-clip `models/objects/r_explode/tris.md2` explosion spec.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2ExplodeClip {
    pub start_frame: usize,
    pub end_frame: usize,
    pub sound_path: &'static str,
    pub dlight_radius: f32,
    pub dlight_rgb: [f32; 3],
}

/// Selects the authentic Q2 `r_explode/tris.md2` clip from `qsrc/quake-2/client/cl_tent.c:835-930`:
/// - `0..=14`: primary rocket/explosion clip (`TE_ROCKET_EXPLOSION` variant A)
/// - `15..=29`: secondary ground/rocket clip (`TE_ROCKET_EXPLOSION` variant B)
/// - `30..=48`: air / grenade explosion clip (`TE_GRENADE_EXPLOSION`)
pub fn q2_r_explode_clip(is_grenade: bool, in_air: bool, variant_b: bool) -> Q2ExplodeClip {
    let (start_frame, end_frame) = if is_grenade || in_air {
        (30, 48)
    } else if variant_b {
        (15, 29)
    } else {
        (0, 14)
    };
    let sound_path = if is_grenade {
        "weapons/grenlx1a.wav"
    } else {
        "weapons/rocklx1a.wav"
    };
    Q2ExplodeClip {
        start_frame,
        end_frame,
        sound_path,
        dlight_radius: 350.0,
        dlight_rgb: [1.0, 0.5, 0.2],
    }
}

// ============================================================================
// 7. Underwater Audio Muffle (Eye-Only) & Q1 BSP Leaf Ambients
// ============================================================================

/// Underwater audio muffle activates ONLY when the player's eye point is in liquid (`waterlevel == 3`).
pub fn underwater_muffle_active(waterlevel: u8, eye_in_liquid: bool) -> bool {
    eye_in_liquid || waterlevel >= 3
}

/// Authentic continuous underwater loop sound path per edition:
/// - Q1: `"ambience/water1.wav"` (`quake/WinQuake/snd_dma.c:237`)
/// - Q2: `"player/watr_un.wav"` (`quake-2/game/p_view.c:631`, `g_spawn.c:915`)
/// - Q3: `"sound/player/underwater.wav"` (`quake-iii-arena/code/cgame/cg_view.c:825`)
pub fn underwater_loop_sound(family: GameEditionFamily) -> &'static str {
    match family {
        GameEditionFamily::Q1 => "ambience/water1.wav",
        GameEditionFamily::Q2 => "player/watr_un.wav",
        GameEditionFamily::Q3 => "sound/player/underwater.wav",
    }
}

/// Authentic `WinQuake/snd_dma.c` `NUM_AMBIENTS = 4` (water, sky, slime, lava) leaf ambient fading.
pub const Q1_NUM_AMBIENTS: usize = 4;
pub const Q1_AMBIENT_LEVEL: f32 = 0.3;
pub const Q1_AMBIENT_FADE_RATE: f32 = 100.0 / 255.0;

pub fn step_q1_leaf_ambients(
    current: &mut [f32; Q1_NUM_AMBIENTS],
    leaf_levels: [u8; Q1_NUM_AMBIENTS],
    dt: f32,
) {
    let max_step = Q1_AMBIENT_FADE_RATE * dt.max(0.0);
    for idx in 0..Q1_NUM_AMBIENTS {
        let target = (leaf_levels[idx] as f32 / 255.0) * Q1_AMBIENT_LEVEL;
        if current[idx] < target {
            current[idx] = (current[idx] + max_step).min(target);
        } else if current[idx] > target {
            current[idx] = (current[idx] - max_step).max(target);
        }
    }
}

// ============================================================================
// 8. Authentic .mdl / .md2 Monster Animation Clip Resolver
// ============================================================================

/// One animation clip (`start` frame index, inclusive `count`, playback `fps`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonsterClip {
    pub start: usize,
    pub count: usize,
    pub fps: f32,
}

impl MonsterClip {
    pub fn end_inclusive(&self) -> usize {
        self.start + self.count.saturating_sub(1)
    }

    pub fn duration_secs(&self) -> f32 {
        (self.count.max(1) as f32) / self.fps.max(1.0)
    }
}

/// Resolved animation clip table for a Q1 `.mdl` or Q2 `.md2` monster model.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterAnimClips {
    pub stand: MonsterClip,
    pub walk: MonsterClip,
    pub run: MonsterClip,
    pub attack: MonsterClip,
    pub attack_melee: MonsterClip,
    pub pain: MonsterClip,
    pub death: MonsterClip,
}

/// Builds authentic monster animation clips from raw `.mdl` / `.md2` frame names,
/// fixing every audit defect:
/// - `knight.mdl` duplicate `attackb1` run-attack vs stand-attack (allows `num == prev_num`
///   continuation so `attackb1, attackb1, attackb2..attackb11` stays one contiguous clip).
/// - 1-frame `Stand` on `tarbaby`/`shalrath`/`wrath`/`s_wrath` (`stand` stays 1 frame, never falls back to walk).
/// - Exact Q2 frame ranges for `infantry`, `gunner`, `soldier`/`soldierh`, `insane`,
///   `gladb`, `boss5`, `stalker`, `chick`/`bitch`, `floater`, `gekk`, `makron`, and `carrier`.
pub fn resolve_monster_anim_clips(model_path: &str, frame_names: &[String]) -> MonsterAnimClips {
    let lower = model_path.to_ascii_lowercase();
    let total = frame_names.len().max(1);

    // Group contiguous frame-name prefixes, allowing duplicate frame numbers (e.g. knight.mdl `attackb1`, `attackb1`)
    let mut groups: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
    let mut cur_prefix = String::new();
    let mut cur_start = 0usize;
    let mut prev_num: Option<u32> = None;

    let split_prefix_num = |raw: &str| -> (String, Option<u32>) {
        let s = raw.trim().to_ascii_lowercase();
        let digit_start = s
            .char_indices()
            .rev()
            .take_while(|(_, c)| c.is_ascii_digit())
            .last()
            .map(|(idx, _)| idx);
        if let Some(idx) = digit_start {
            let prefix = s[..idx].to_string();
            let num = s[idx..].parse::<u32>().ok();
            (prefix, num)
        } else {
            (s, None)
        }
    };

    for (idx, name) in frame_names.iter().enumerate() {
        let (prefix, num) = split_prefix_num(name);
        let continues = idx > 0
            && prefix == cur_prefix
            && match (prev_num, num) {
                (Some(p), Some(c)) => c == p + 1 || c == p,
                _ => true,
            };
        if !continues {
            if idx > 0 && !cur_prefix.is_empty() {
                groups
                    .entry(cur_prefix.clone())
                    .or_default()
                    .push((cur_start, idx - cur_start));
            }
            cur_prefix = prefix;
            cur_start = idx;
        }
        prev_num = num;
    }
    if !frame_names.is_empty() && !cur_prefix.is_empty() {
        groups
            .entry(cur_prefix)
            .or_default()
            .push((cur_start, frame_names.len() - cur_start));
    }

    let find_prefix = |prefixes: &[&str], min_count: usize| -> Option<MonsterClip> {
        for &p in prefixes {
            if let Some(runs) = groups.get(p) {
                if let Some(&(start, count)) = runs.iter().find(|&&(_, c)| c >= min_count) {
                    return Some(MonsterClip {
                        start,
                        count,
                        fps: 10.0,
                    });
                }
            }
            // Handle sub-clip numbered prefixes like `attak1`, `attak2`, `attak4`, `pain1`, `death1`
            // where trailing digits absorb the sub-clip index (`attak101..115` -> prefix `attak`).
            if p.as_bytes().last().is_some_and(|b| b.is_ascii_digit()) {
                let mut idx = 0usize;
                while idx < frame_names.len() {
                    if frame_names[idx].trim().to_ascii_lowercase().starts_with(p) {
                        let start = idx;
                        while idx < frame_names.len()
                            && frame_names[idx].trim().to_ascii_lowercase().starts_with(p)
                        {
                            idx += 1;
                        }
                        let count = idx - start;
                        if count >= min_count {
                            return Some(MonsterClip {
                                start,
                                count,
                                fps: 10.0,
                            });
                        }
                    } else {
                        idx += 1;
                    }
                }
            }
        }
        None
    };

    let find_exact_range = |start_name: &str, end_name: &str| -> Option<MonsterClip> {
        let s_lower = start_name.to_ascii_lowercase();
        let e_lower = end_name.to_ascii_lowercase();
        let start = frame_names
            .iter()
            .position(|f| f.trim().to_ascii_lowercase() == s_lower)?;
        let end = frame_names
            .iter()
            .rposition(|f| f.trim().to_ascii_lowercase() == e_lower)?;
        if end >= start {
            Some(MonsterClip {
                start,
                count: end - start + 1,
                fps: 10.0,
            })
        } else {
            None
        }
    };

    let default_clip = MonsterClip {
        start: 0,
        count: 1.min(total),
        fps: 10.0,
    };

    // Q1 1-frame Stand monsters: tarbaby, shalrath, wrath, s_wrath
    let is_q1_single_frame_stand =
        lower.contains("tarbaby") || lower.contains("shalrath") || lower.contains("wrath");

    let mut stand = if lower.contains("/infantry/") {
        find_exact_range("stand50", "stand71")
            .or_else(|| find_prefix(&["stand"], 1))
            .unwrap_or(default_clip)
    } else if lower.contains("/gunner/") {
        find_exact_range("stand01", "stand30")
            .or_else(|| find_prefix(&["stand"], 1))
            .unwrap_or(default_clip)
    } else if lower.contains("/insane/") {
        find_exact_range("stand60", "stand65")
            .or_else(|| find_prefix(&["stand"], 1))
            .unwrap_or(default_clip)
    } else if is_q1_single_frame_stand {
        find_prefix(&["stand", "walk"], 1)
            .map(|c| MonsterClip {
                start: c.start,
                count: 1,
                fps: 10.0,
            })
            .unwrap_or(default_clip)
    } else {
        find_prefix(&["stand", "idle", "hover", "swim", "walk"], 1).unwrap_or(default_clip)
    };

    let mut walk = if lower.contains("/soldier") {
        find_exact_range("walk205", "walk224")
            .or_else(|| find_prefix(&["walk", "run"], 1))
            .unwrap_or(stand)
    } else {
        find_prefix(&["walk", "run", "prowl", "fly", "swim", "hover"], 1).unwrap_or(stand)
    };

    let mut run = if lower.contains("/soldier") {
        find_exact_range("run03", "run08")
            .or_else(|| find_prefix(&["run", "walk"], 1))
            .unwrap_or(walk)
    } else {
        find_prefix(&["run", "walk", "fly", "swim", "hover"], 1).unwrap_or(walk)
    };

    let mut attack = if lower.contains("/knight.mdl") || lower.ends_with("knight.mdl") {
        // Knight stand-attack is `attackb` (contains duplicate `attackb1` frame)
        find_prefix(&["attackb", "attack"], 1).unwrap_or(run)
    } else if lower.contains("/infantry/") {
        find_prefix(&["attak1", "attack1", "attak"], 1).unwrap_or(run)
    } else if lower.contains("/gunner/") {
        find_prefix(&["attak2", "attak1", "attak"], 1).unwrap_or(run)
    } else if lower.contains("/soldier") {
        find_exact_range("attak401", "attak406")
            .or_else(|| find_prefix(&["attak4", "attak1", "attak"], 1))
            .unwrap_or(run)
    } else if lower.contains("/gladb/") || lower.contains("/gladiatr/") {
        find_prefix(&["attak4", "attak3", "attak"], 1).unwrap_or(run)
    } else if lower.contains("/boss5/") || lower.contains("/boss1/") {
        find_prefix(&["attak1", "attak2", "attak"], 1).unwrap_or(run)
    } else if lower.contains("/stalker/") {
        find_exact_range("run01", "run04")
            .or_else(|| find_prefix(&["run", "attack"], 1))
            .unwrap_or(run)
    } else if lower.contains("/bitch/") || lower.contains("/chick/") {
        find_exact_range("attak101", "attak132")
            .or_else(|| find_prefix(&["attak1", "attak"], 1))
            .unwrap_or(run)
    } else if lower.contains("/float/") || lower.contains("/floater/") {
        find_exact_range("attak101", "attak114")
            .or_else(|| find_prefix(&["attak1", "attak"], 1))
            .unwrap_or(run)
    } else if lower.contains("/gekk/") {
        find_exact_range("spit_01", "spit_07")
            .or_else(|| find_prefix(&["spit_", "attack"], 1))
            .unwrap_or(run)
    } else if lower.contains("/makron/")
        || lower.contains("/boss3/jorg")
        || lower.contains("/boss3/rider")
    {
        find_prefix(&["attak4", "attak3", "attak5", "attak"], 1).unwrap_or(run)
    } else {
        find_prefix(
            &[
                "attackb", "attack", "attak1", "attak2", "attak", "magic", "shoot", "fire",
                "swing", "smash", "leap", "bite",
            ],
            1,
        )
        .unwrap_or(run)
    };

    let mut attack_melee = if lower.contains("/knight.mdl") || lower.ends_with("knight.mdl") {
        // Knight run-attack is `runattack`
        find_prefix(&["runattack", "attackb"], 1).unwrap_or(attack)
    } else if lower.contains("/infantry/") {
        find_prefix(&["attak2", "attak1"], 1).unwrap_or(attack)
    } else if lower.contains("/stalker/") {
        find_exact_range("attack01", "attack08")
            .or_else(|| find_prefix(&["attack"], 1))
            .unwrap_or(attack)
    } else if lower.contains("/bitch/") || lower.contains("/chick/") {
        find_exact_range("attak201", "attak216")
            .or_else(|| find_prefix(&["attak2"], 1))
            .unwrap_or(attack)
    } else if lower.contains("/float/") || lower.contains("/floater/") {
        find_exact_range("attak201", "attak225")
            .or_else(|| find_prefix(&["attak2"], 1))
            .unwrap_or(attack)
    } else if lower.contains("/gekk/") {
        find_exact_range("clawatk3_01", "clawatk3_09")
            .or_else(|| find_prefix(&["clawatk3_", "clawatk"], 1))
            .unwrap_or(attack)
    } else if lower.contains("/gladb/") || lower.contains("/gladiatr/") {
        find_prefix(&["melee", "attak1"], 1).unwrap_or(attack)
    } else {
        find_prefix(&["melee", "bite", "swing", "smash", "leap", "attak2"], 1).unwrap_or(attack)
    };

    let pain = if lower.contains("/carrier/") {
        find_exact_range("spawn01", "spawn04")
            .or_else(|| find_prefix(&["pain1", "pain"], 1))
            .unwrap_or(stand)
    } else {
        find_prefix(&["pain1", "paina", "pain", "hurt"], 1).unwrap_or(stand)
    };

    let death = find_prefix(&["death1", "deatha", "death", "die", "deth"], 1).unwrap_or(stand);

    // Clamp every clip cleanly into frame_names bounds
    let clamp_clip = |c: &mut MonsterClip| {
        if c.start >= total {
            c.start = 0;
        }
        c.count = c.count.max(1).min(total - c.start);
    };
    clamp_clip(&mut stand);
    clamp_clip(&mut walk);
    clamp_clip(&mut run);
    clamp_clip(&mut attack);
    clamp_clip(&mut attack_melee);

    MonsterAnimClips {
        stand,
        walk,
        run,
        attack,
        attack_melee,
        pain,
        death,
    }
}
