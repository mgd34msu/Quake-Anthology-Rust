// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 player-state presentation kernels. Pure core of
//! `src/content/q3/presentation/player-state.ts` (cg_playerstate.c):
//! ammo scoring, damage kicks, reward stack, warning thresholds, local
//! sounds, and the `PlayerStateRuntime` transition glue.

use quake_contracts::ui::{ArsenalAmmoWarning, WeaponHudStatus};

use crate::q3_arsenal::{
    WP_GRENADE_LAUNCHER, WP_MACHINEGUN, WP_PROX_LAUNCHER, WP_RAILGUN, WP_ROCKET_LAUNCHER,
    WP_SHOTGUN,
};
use crate::q3_presentation_runtime::ClientReward;
use crate::q3_ref_entity::SceneShader;
use crate::q3_team_scoring::{PW_BLUEFLAG, PW_NEUTRALFLAG, PW_REDFLAG};
use crate::{GameType, PersistentIndex, Team};

pub const LOCAL_SOUND: i32 = 6;
pub const ANNOUNCER: i32 = 7;
pub const AMMO_SLOW_WEIGHT: i32 = 1000;
pub const AMMO_FAST_WEIGHT: i32 = 200;
pub const AMMO_SUFFICIENT: i32 = 5000;
pub const KICK_HEALTH_SCALE: f64 = 40.0;
pub const KICK_MIN: f64 = 5.0;
pub const KICK_MAX: f64 = 10.0;
pub const KICK_DURATION: i32 = 500;
pub const DAMAGE_LANES: i32 = 1;
pub const REWARD_STACK_CAP: i32 = 9;
pub const RANK_TIE: i32 = 0x4000;
pub const EVENT_BACKTRACE: i32 = 16;
/// `MoveType.PM_INTERMISSION` in `movement/q3/constants.ts` (q_shared.h
/// value 5; cf. `q3_snapshot_state::PM_INTERMISSION`).
pub const PM_INTERMISSION: i32 = 5;

/// `PlayerStateSound` in `src/content/q3/presentation/player-state.ts`:
/// the `sounds` record keys (`startLocalSound` / `addBufferedSound`
/// arguments). `PcmSound` (quake-audio, not a quake-content
/// dependency) is carried as an `Option<String>` asset path, as
/// `q3_players` does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlayerStateSound {
    NoAmmoSound,
    HitSound,
    HitTeamSound,
    CaptureAwardSound,
    ImpressiveSound,
    ExcellentSound,
    HumiliationSound,
    DefendSound,
    AssistSound,
    DeniedSound,
    HolyShitSound,
    YouHaveFlagSound,
    TakenLeadSound,
    TiedLeadSound,
    LostLeadSound,
    SuddenDeathSound,
    OneMinuteSound,
    FiveMinuteSound,
    OneFragSound,
    TwoFragSound,
    ThreeFragSound,
}

impl PlayerStateSound {
    pub const ALL: [Self; 21] = [
        PlayerStateSound::NoAmmoSound,
        PlayerStateSound::HitSound,
        PlayerStateSound::HitTeamSound,
        PlayerStateSound::CaptureAwardSound,
        PlayerStateSound::ImpressiveSound,
        PlayerStateSound::ExcellentSound,
        PlayerStateSound::HumiliationSound,
        PlayerStateSound::DefendSound,
        PlayerStateSound::AssistSound,
        PlayerStateSound::DeniedSound,
        PlayerStateSound::HolyShitSound,
        PlayerStateSound::YouHaveFlagSound,
        PlayerStateSound::TakenLeadSound,
        PlayerStateSound::TiedLeadSound,
        PlayerStateSound::LostLeadSound,
        PlayerStateSound::SuddenDeathSound,
        PlayerStateSound::OneMinuteSound,
        PlayerStateSound::FiveMinuteSound,
        PlayerStateSound::OneFragSound,
        PlayerStateSound::TwoFragSound,
        PlayerStateSound::ThreeFragSound,
    ];

    pub fn name(self) -> &'static str {
        match self {
            PlayerStateSound::NoAmmoSound => "noAmmoSound",
            PlayerStateSound::HitSound => "hitSound",
            PlayerStateSound::HitTeamSound => "hitTeamSound",
            PlayerStateSound::CaptureAwardSound => "captureAwardSound",
            PlayerStateSound::ImpressiveSound => "impressiveSound",
            PlayerStateSound::ExcellentSound => "excellentSound",
            PlayerStateSound::HumiliationSound => "humiliationSound",
            PlayerStateSound::DefendSound => "defendSound",
            PlayerStateSound::AssistSound => "assistSound",
            PlayerStateSound::DeniedSound => "deniedSound",
            PlayerStateSound::HolyShitSound => "holyShitSound",
            PlayerStateSound::YouHaveFlagSound => "youHaveFlagSound",
            PlayerStateSound::TakenLeadSound => "takenLeadSound",
            PlayerStateSound::TiedLeadSound => "tiedLeadSound",
            PlayerStateSound::LostLeadSound => "lostLeadSound",
            PlayerStateSound::SuddenDeathSound => "suddenDeathSound",
            PlayerStateSound::OneMinuteSound => "oneMinuteSound",
            PlayerStateSound::FiveMinuteSound => "fiveMinuteSound",
            PlayerStateSound::OneFragSound => "oneFragSound",
            PlayerStateSound::TwoFragSound => "twoFragSound",
            PlayerStateSound::ThreeFragSound => "threeFragSound",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "noAmmoSound" => Some(PlayerStateSound::NoAmmoSound),
            "hitSound" => Some(PlayerStateSound::HitSound),
            "hitTeamSound" => Some(PlayerStateSound::HitTeamSound),
            "captureAwardSound" => Some(PlayerStateSound::CaptureAwardSound),
            "impressiveSound" => Some(PlayerStateSound::ImpressiveSound),
            "excellentSound" => Some(PlayerStateSound::ExcellentSound),
            "humiliationSound" => Some(PlayerStateSound::HumiliationSound),
            "defendSound" => Some(PlayerStateSound::DefendSound),
            "assistSound" => Some(PlayerStateSound::AssistSound),
            "deniedSound" => Some(PlayerStateSound::DeniedSound),
            "holyShitSound" => Some(PlayerStateSound::HolyShitSound),
            "youHaveFlagSound" => Some(PlayerStateSound::YouHaveFlagSound),
            "takenLeadSound" => Some(PlayerStateSound::TakenLeadSound),
            "tiedLeadSound" => Some(PlayerStateSound::TiedLeadSound),
            "lostLeadSound" => Some(PlayerStateSound::LostLeadSound),
            "suddenDeathSound" => Some(PlayerStateSound::SuddenDeathSound),
            "oneMinuteSound" => Some(PlayerStateSound::OneMinuteSound),
            "fiveMinuteSound" => Some(PlayerStateSound::FiveMinuteSound),
            "oneFragSound" => Some(PlayerStateSound::OneFragSound),
            "twoFragSound" => Some(PlayerStateSound::TwoFragSound),
            "threeFragSound" => Some(PlayerStateSound::ThreeFragSound),
            _ => None,
        }
    }
}

/// `MissionPlayerStateSound` in `player-state.ts`: the
/// `missionSounds` record keys (missionpack product only).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MissionPlayerStateSound {
    HitSoundHighArmor,
    HitSoundLowArmor,
    FirstImpressiveSound,
    FirstExcellentSound,
    FirstHumiliationSound,
}

impl MissionPlayerStateSound {
    pub const ALL: [Self; 5] = [
        MissionPlayerStateSound::HitSoundHighArmor,
        MissionPlayerStateSound::HitSoundLowArmor,
        MissionPlayerStateSound::FirstImpressiveSound,
        MissionPlayerStateSound::FirstExcellentSound,
        MissionPlayerStateSound::FirstHumiliationSound,
    ];

    pub fn name(self) -> &'static str {
        match self {
            MissionPlayerStateSound::HitSoundHighArmor => "hitSoundHighArmor",
            MissionPlayerStateSound::HitSoundLowArmor => "hitSoundLowArmor",
            MissionPlayerStateSound::FirstImpressiveSound => "firstImpressiveSound",
            MissionPlayerStateSound::FirstExcellentSound => "firstExcellentSound",
            MissionPlayerStateSound::FirstHumiliationSound => "firstHumiliationSound",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "hitSoundHighArmor" => Some(MissionPlayerStateSound::HitSoundHighArmor),
            "hitSoundLowArmor" => Some(MissionPlayerStateSound::HitSoundLowArmor),
            "firstImpressiveSound" => Some(MissionPlayerStateSound::FirstImpressiveSound),
            "firstExcellentSound" => Some(MissionPlayerStateSound::FirstExcellentSound),
            "firstHumiliationSound" => Some(MissionPlayerStateSound::FirstHumiliationSound),
            _ => None,
        }
    }
}

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Ammo reservoir score across owned weapons, short-circuiting past 5000.
pub fn ammo_score(ammos: &[(i32, bool)]) -> i32 {
    let mut total = 0i32;
    for (ammo, slow) in ammos {
        total = total.wrapping_add(ammo.wrapping_mul(if *slow {
            AMMO_SLOW_WEIGHT
        } else {
            AMMO_FAST_WEIGHT
        }));
        if total >= AMMO_SUFFICIENT {
            return total;
        }
    }
    total
}

/// Damage kick: health-scaled, clamped to [5, 10].
pub fn damage_kick(damage: i32, health: i32) -> f64 {
    let scale = if health < 40 {
        1.0
    } else {
        f(KICK_HEALTH_SCALE / health as f64)
    };
    f(f(damage as f64) * scale).clamp(KICK_MIN, KICK_MAX)
}

/// Damage X/Y clamped into [-1, 1].
pub fn clamp_damage(value: f64) -> f64 {
    value.clamp(-1.0, 1.0)
}

/// Damage kick end time: time + 500.
pub fn kick_end_time(time: i32) -> i32 {
    time.wrapping_add(KICK_DURATION)
}

/// Attackee armor/health packed bytes.
pub fn attackee_packed(armor: i32, health: i32) -> (i32, i32) {
    (armor & 255, health >> 8)
}

/// High-armor hit sound gate.
pub fn high_armor_hit(armor: i32) -> bool {
    armor > 50
}

/// Reward stack full past 9 entries.
pub fn reward_full(stack: i32) -> bool {
    stack >= REWARD_STACK_CAP
}

/// Timelimit warning thresholds in ms (sudden death, 1-minute, 5-minute).
pub fn timelimit_msec(warning: u8, limit_minutes: i32) -> i32 {
    match warning {
        4 => limit_minutes
            .wrapping_add(2)
            .wrapping_mul(60)
            .wrapping_mul(1000),
        2 => (limit_minutes - 1).wrapping_mul(60).wrapping_mul(1000),
        _ => (limit_minutes - 5).wrapping_mul(60).wrapping_mul(1000),
    }
}

/// Fraglimit warning scores (1/2/3 frags remaining).
pub fn fraglimit_score(warning: u8, fraglimit: i32) -> i32 {
    match warning {
        4 => fraglimit - 1,
        2 => fraglimit - 2,
        _ => fraglimit - 3,
    }
}

/// Slow-weight ammo class in `checkAmmo` (`player-state.ts`): rocket,
/// grenade, rail, shotgun, plus the missionpack proximity launcher.
pub fn is_slow_ammo_weapon(weapon: i32, is_missionpack: bool) -> bool {
    weapon == WP_ROCKET_LAUNCHER
        || weapon == WP_GRENADE_LAUNCHER
        || weapon == WP_RAILGUN
        || weapon == WP_SHOTGUN
        || (is_missionpack && weapon == WP_PROX_LAUNCHER)
}

/// Fallback `checkAmmo` reservoir loop (`player-state.ts`): from the
/// weapons bitmask and ammo slots, sum owned weapons (slow 1000 /
/// fast 200) starting at `WP_MACHINEGUN`, returning early past
/// `AMMO_SUFFICIENT`. `product` selects `crate::weapon_count`;
/// `ammo_slots` is indexed by weapon number.
pub fn weighted_ammo_for(weapons_bits: i32, ammo_slots: &[i32], product: &str) -> i32 {
    let count = crate::weapon_count(product);
    let is_missionpack = product == "missionpack";
    let mut total = 0i32;
    let mut weapon = WP_MACHINEGUN;
    while weapon < count {
        if weapons_bits & (1 << weapon) != 0 {
            let ammo = ammo_slots.get(weapon as usize).copied().unwrap_or(0);
            total = total.wrapping_add(ammo.wrapping_mul(
                if is_slow_ammo_weapon(weapon, is_missionpack) {
                    AMMO_SLOW_WEIGHT
                } else {
                    AMMO_FAST_WEIGHT
                },
            ));
            if total >= AMMO_SUFFICIENT {
                return total;
            }
        }
        weapon = weapon.wrapping_add(1);
    }
    total
}

/// `PlayerStateRuntime` constructor guard (`player-state.ts`):
/// state, host, and static-state products must agree.
pub fn check_transition_products(
    state_product: &str,
    host_product: &str,
    static_product: &str,
) -> Result<(), String> {
    if state_product != host_product || state_product != static_product {
        return Err("Player-state transition product mismatch".to_string());
    }
    Ok(())
}

// --- Live layer: PlayerStateRuntime ---
// Port of `PlayerStateRuntime` in `src/content/q3/presentation/player-state.ts`:
// ammo warnings, damage kicks, respawn bookkeeping, predictable-event
// backtrace, and the reward stack.

/// `RewardMedal` in `player-state.ts`: the `medals` record keys
/// (`SceneShader | null` handles in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RewardMedal {
    MedalCapture,
    MedalImpressive,
    MedalExcellent,
    MedalGauntlet,
    MedalDefend,
    MedalAssist,
}

impl RewardMedal {
    pub const ALL: [Self; 6] = [
        RewardMedal::MedalCapture,
        RewardMedal::MedalImpressive,
        RewardMedal::MedalExcellent,
        RewardMedal::MedalGauntlet,
        RewardMedal::MedalDefend,
        RewardMedal::MedalAssist,
    ];

    pub fn name(self) -> &'static str {
        match self {
            RewardMedal::MedalCapture => "medalCapture",
            RewardMedal::MedalImpressive => "medalImpressive",
            RewardMedal::MedalExcellent => "medalExcellent",
            RewardMedal::MedalGauntlet => "medalGauntlet",
            RewardMedal::MedalDefend => "medalDefend",
            RewardMedal::MedalAssist => "medalAssist",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "medalCapture" => Some(RewardMedal::MedalCapture),
            "medalImpressive" => Some(RewardMedal::MedalImpressive),
            "medalExcellent" => Some(RewardMedal::MedalExcellent),
            "medalGauntlet" => Some(RewardMedal::MedalGauntlet),
            "medalDefend" => Some(RewardMedal::MedalDefend),
            "medalAssist" => Some(RewardMedal::MedalAssist),
            _ => None,
        }
    }
}

/// `WeaponHudReader` return snapshot in `player-state.ts`
/// (`{ status: WeaponHudStatus | null, warning: ArsenalAmmoWarning }`).
/// Reuses `quake-contracts` `WeaponHudStatus` / `ArsenalAmmoWarning`;
/// only `warning` is read by `checkAmmo`.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponHudSnapshot {
    pub status: Option<WeaponHudStatus>,
    pub warning: ArsenalAmmoWarning,
}

/// `WeaponHudReader` in `player-state.ts`: the optional `weaponHud`
/// data-provider closure (`() => { status, warning }`). Named trait
/// callback per the crate sibling pattern (`q3_mission_hud`
/// `MissionOwnerDrawHost`); assembly stays with the integrator.
pub trait WeaponHudReader {
    fn read(&self) -> WeaponHudSnapshot;
}

/// `PlayerStateHost` seam.
pub trait PlayerStateHost {
    fn start_local_sound(&mut self, sound: &str, channel: i32);
    fn add_buffered_sound(&mut self, sound: &str);
    fn print(&mut self, text: &str);
    fn weapon_hud_warning(&self) -> Option<&'static str>;
    /// Typed `weaponHud` reader (`WeaponHudReader` in `player-state.ts`).
    /// `Some` is TS `weaponHud !== undefined`; `check_ammo` reads only
    /// `warning`. Defaults to no reader; hosts with a HUD override it.
    fn weapon_hud(&self) -> Option<WeaponHudSnapshot> {
        None
    }
    /// `sounds` record (`PlayerStateSound` -> `PcmSound | null`).
    /// Carried as an `Option<String>` asset path (no quake-audio
    /// dependency). Defaults to `None`.
    fn sound_asset(&self, _sound: PlayerStateSound) -> Option<String> {
        None
    }
    /// `missionSounds` record (`MissionPlayerStateSound` ->
    /// `PcmSound | null`, missionpack only). Defaults to `None`.
    fn mission_sound_asset(&self, _sound: MissionPlayerStateSound) -> Option<String> {
        None
    }
    /// `medals` record (`RewardMedal` -> `SceneShader | null`).
    /// Defaults to `None`.
    fn medal_shader(&self, _medal: RewardMedal) -> Option<SceneShader> {
        None
    }
    /// `entityEvent` dispatch (entityEvent leg of `cg_playerstate.c`).
    /// Defaults to no-op; hosts that present events override it.
    fn entity_event(&mut self, _event: i32, _parm: i32) {}
    /// Whether to warn on a changed predicted event.
    fn show_miss(&self) -> bool {
        false
    }
    /// `predictedPlayerState` queue refill gate (mirrors `showMiss` warning).
    fn pain_event(&mut self, _health: i32) {}
    /// `host.product === "missionpack"` (`PlayerStateHost` in
    /// `player-state.ts`): missionpack hit sounds and first-medal
    /// variants in `check_local_sounds`. Defaults to baseq3.
    fn product_is_missionpack(&self) -> bool {
        false
    }
}

/// Damage channel state (`damageFeedback`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageKick {
    pub x: f64,
    pub y: f64,
    pub roll: f64,
    pub pitch: f64,
    pub value: f64,
}

/// `PlayerStateRuntime` live state.
#[derive(Debug, Clone)]
pub struct PlayerStateRuntime {
    pub time: i32,
    pub attacker_time: i32,
    pub low_ammo_warning: i32,
    pub damage: DamageKick,
    pub damage_time: i32,
    pub damage_kick_end: f64,
    pub reward_stack: Vec<&'static str>,
    pub predictable: [i32; EVENT_BACKTRACE as usize],
    pub event_sequence: i32,
    pub view_axis: [[f64; 3]; 3],
    // `ClientGameState` fields (`state.ts`) read/written by
    // `check_local_sounds` / `transition_full` (`player-state.ts`).
    pub this_frame_teleport: bool,
    pub weapon_select: i32,
    pub weapon_select_time: i32,
    pub map_restart: bool,
    pub duck_change: f64,
    pub duck_time: i32,
    pub intermission_started: bool,
    pub warmup: i32,
    pub timelimit_warnings: i32,
    pub fraglimit_warnings: i32,
    /// Full reward entries (`rewards[10]` leg; `push_reward_entry`).
    pub reward_entries: Vec<ClientReward>,
}

impl Default for PlayerStateRuntime {
    fn default() -> Self {
        Self {
            time: 0,
            attacker_time: 0,
            low_ammo_warning: 0,
            damage: DamageKick {
                x: 0.0,
                y: 0.0,
                roll: 0.0,
                pitch: 0.0,
                value: 0.0,
            },
            damage_time: 0,
            damage_kick_end: 0.0,
            reward_stack: Vec::new(),
            predictable: [0; EVENT_BACKTRACE as usize],
            event_sequence: 0,
            view_axis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            this_frame_teleport: false,
            weapon_select: 0,
            weapon_select_time: 0,
            map_restart: false,
            duck_change: 0.0,
            duck_time: 0,
            intermission_started: false,
            warmup: 0,
            timelimit_warnings: 0,
            fraglimit_warnings: 0,
            reward_entries: Vec::new(),
        }
    }
}

impl PlayerStateRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    /// `checkAmmo` — empty/low warning edge with one sound.
    pub fn check_ammo<H: PlayerStateHost>(&mut self, host: &mut H, ammos: &[(i32, bool)]) {
        if let Some(snapshot) = host.weapon_hud() {
            let next = match snapshot.warning {
                ArsenalAmmoWarning::Empty => 2,
                ArsenalAmmoWarning::Low => 1,
                ArsenalAmmoWarning::NoneWarning => 0,
            };
            let previous = self.low_ammo_warning;
            self.low_ammo_warning = next;
            if next != 0 && next != previous {
                host.start_local_sound(PlayerStateSound::NoAmmoSound.name(), LOCAL_SOUND);
            }
            return;
        }
        if let Some(warning) = host.weapon_hud_warning() {
            let next = match warning {
                "empty" => 2,
                "low" => 1,
                _ => 0,
            };
            let previous = self.low_ammo_warning;
            self.low_ammo_warning = next;
            if next != 0 && next != previous {
                host.start_local_sound("noAmmoSound", LOCAL_SOUND);
            }
            return;
        }
        let total = ammo_score(ammos);
        if total >= AMMO_SUFFICIENT {
            self.low_ammo_warning = 0;
            return;
        }
        let previous = self.low_ammo_warning;
        self.low_ammo_warning = if total == 0 { 2 } else { 1 };
        if self.low_ammo_warning != previous {
            host.start_local_sound("noAmmoSound", LOCAL_SOUND);
        }
    }

    /// `damageFeedback` kick from directional bytes.
    pub fn damage_feedback(
        &mut self,
        yaw_byte: i32,
        pitch_byte: i32,
        damage: i32,
        health: i32,
        server_time: i32,
    ) {
        self.attacker_time = self.time;
        let kick = damage_kick(damage, health);
        if yaw_byte == 255 && pitch_byte == 255 {
            self.damage.x = 0.0;
            self.damage.y = 0.0;
            self.damage.roll = 0.0;
            self.damage.pitch = -kick;
        } else {
            self.directional_kick(yaw_byte, pitch_byte, damage, health, self.view_axis);
        }
        self.damage.value = kick.min(10.0);
        self.damage_kick_end = kick_end_time(self.time) as f64;
        self.damage_time = server_time;
    }

    /// Directional kick with host view axis.
    pub fn directional_kick(
        &mut self,
        yaw_byte: i32,
        pitch_byte: i32,
        damage: i32,
        health: i32,
        view_axis: [[f64; 3]; 3],
    ) {
        let kick = damage_kick(damage, health);
        let pitch = f(f(f(pitch_byte as f64) / 255.0) * 360.0);
        let yaw = f(f(f(yaw_byte as f64) / 255.0) * 360.0);
        let forward = angle_forward(pitch, yaw);
        let direction = [-forward[0], -forward[1], -forward[2]];
        let front = direction[0] * view_axis[0][0]
            + direction[1] * view_axis[0][1]
            + direction[2] * view_axis[0][2];
        let left = direction[0] * view_axis[1][0]
            + direction[1] * view_axis[1][1]
            + direction[2] * view_axis[1][2];
        let up = direction[0] * view_axis[2][0]
            + direction[1] * view_axis[2][1]
            + direction[2] * view_axis[2][2];
        let distance = f(f(f(front * front) + f(left * left)).sqrt()).max(0.1);
        // `player-state.ts` applies `roll`/`pitch` before the `front`
        // floor; the `x` lane alone uses the floored `front`.
        self.damage.roll = f(kick * left);
        self.damage.pitch = f(-kick * front);
        let front = front.max(0.1);
        self.damage.x = clamp_damage(-left / front);
        self.damage.y = clamp_damage(up / distance);
        self.damage.value = kick.min(10.0);
    }

    /// `respawn` bookkeeping — teleport + weapon select.
    pub fn respawn(&mut self, weapon: i32) -> (bool, i32, i32) {
        self.apply_respawn(weapon);
        (
            self.this_frame_teleport,
            self.weapon_select_time,
            self.weapon_select,
        )
    }

    /// Reward stack push with the 9-cap.
    pub fn push_reward(&mut self, medal: &'static str) -> bool {
        if reward_full(self.reward_stack.len() as i32) {
            return false;
        }
        self.reward_stack.push(medal);
        true
    }

    /// Predictable-event backtrace window check.
    pub fn event_changed(&self, index: i32, current_event: i32) -> bool {
        if index < self.event_sequence.wrapping_sub(EVENT_BACKTRACE) {
            return true;
        }
        self.predictable[(index & 15) as usize] != current_event
    }

    pub fn record_event(&mut self, index: i32, event: i32) {
        self.predictable[(index & 15) as usize] = event;
        self.event_sequence = self.event_sequence.wrapping_add(1);
    }

    /// `checkPlayerstateEvents` (external event + predictable-event queue).
    /// Mirrors `PlayerStateRuntime.checkPlayerstateEvents` in `player-state.ts`.
    pub fn check_playerstate_events<H: PlayerStateHost>(
        &mut self,
        host: &mut H,
        current: &PlayerStateEventSnapshot,
        previous: &PlayerStateEventSnapshot,
    ) {
        if current.external_event != 0 && current.external_event != previous.external_event {
            host.entity_event(current.external_event, current.external_event_parm);
        }
        let start = current.event_sequence.wrapping_sub(2);
        let prev_start = previous.event_sequence.wrapping_sub(2);
        let mut index = start;
        while index != current.event_sequence {
            let slot = (index & 1) as usize;
            let is_new = index >= previous.event_sequence
                || (index > prev_start && current.events[slot] != previous.events[slot]);
            if is_new {
                let event = current.events[slot];
                let parm = current.event_parms[slot];
                host.entity_event(event, parm);
                self.predictable[(index & 15) as usize] = event;
                self.event_sequence = self.event_sequence.wrapping_add(1);
            }
            index = index.wrapping_add(1);
        }
    }

    /// `checkChangedPredictableEvents` (reconciliation after prediction).
    /// Mirrors `PlayerStateRuntime.checkChangedPredictableEvents` in
    /// `player-state.ts`.
    pub fn check_changed_predictable_events<H: PlayerStateHost>(
        &mut self,
        host: &mut H,
        ps: &PlayerStateEventSnapshot,
    ) {
        let start = ps.event_sequence.wrapping_sub(2);
        let mut index = start;
        while index != ps.event_sequence {
            if index >= self.event_sequence {
                index = index.wrapping_add(1);
                continue;
            }
            let window_floor = self.event_sequence.wrapping_sub(EVENT_BACKTRACE);
            if index > window_floor {
                let slot = (index & 1) as usize;
                if ps.events[slot] != self.predictable[(index & 15) as usize] {
                    let event = ps.events[slot];
                    let parm = ps.event_parms[slot];
                    host.entity_event(event, parm);
                    self.predictable[(index & 15) as usize] = event;
                    if host.show_miss() {
                        host.print("WARNING: changed predicted event\n");
                    }
                }
            }
            index = index.wrapping_add(1);
        }
    }

    /// `transitionPlayerState` glue: damage feedback, respawn bookkeeping,
    /// ammo check, and the entity-event dispatch. `current_viewheight` /
    /// `previous_viewheight` cover the duck delta; the snapshot covers the
    /// queue. Returns `true` when the viewheight changed (caller records
    /// `duckChange`/`duckTime` like TS).
    pub fn transition_player_state<H: PlayerStateHost>(
        &mut self,
        host: &mut H,
        current: &PlayerStateEventSnapshot,
        previous: &PlayerStateEventSnapshot,
        current_damage_event: i32,
        previous_damage_event: i32,
        damage_yaw: i32,
        damage_pitch: i32,
        damage_count: i32,
        health: i32,
        weapon: i32,
        server_time: i32,
        spawn_changed: bool,
        viewheight: i32,
        previous_viewheight: i32,
    ) -> bool {
        if current_damage_event != previous_damage_event && damage_count != 0 {
            self.damage_feedback(damage_yaw, damage_pitch, damage_count, health, server_time);
        }
        if spawn_changed {
            self.apply_respawn(weapon);
        }
        if self.map_restart {
            self.apply_respawn(weapon);
            self.map_restart = false;
        }
        self.check_playerstate_events(host, current, previous);
        viewheight != previous_viewheight
    }

    /// `respawn` field records (`PlayerStateRuntime.respawn` in
    /// `player-state.ts`): teleport flag plus weapon-select stamp.
    pub fn apply_respawn(&mut self, weapon: i32) {
        self.this_frame_teleport = true;
        self.weapon_select_time = self.time;
        self.weapon_select = weapon;
    }

    /// `pushReward` (`player-state.ts`): full
    /// `ClientReward { sound, shader, count }` entry with the 9-cap.
    /// Returns `false` when full (TS silently skips the push).
    pub fn push_reward_entry(&mut self, entry: ClientReward) -> bool {
        if reward_full(self.reward_entries.len() as i32) {
            return false;
        }
        self.reward_entries.push(entry);
        true
    }

    /// `checkLocalSounds` (`PlayerStateRuntime.checkLocalSounds` in
    /// `player-state.ts`): hit sounds, pain events, medal awards,
    /// lead changes, and timelimit/fraglimit warnings. Mirrors the
    /// TS order exactly: team-change abort, hit sound, pain, the
    /// intermission gate, then awards and warnings.
    pub fn check_local_sounds<H: PlayerStateHost>(
        &mut self,
        host: &mut H,
        current: &PlayerStatePersistSnapshot,
        previous: &PlayerStatePersistSnapshot,
        statics: &PlayerStateStaticSnapshot,
    ) {
        fn pers(snap: &PlayerStatePersistSnapshot, index: PersistentIndex) -> i32 {
            snap.persistant[index as usize]
        }

        if pers(current, PersistentIndex::Team) != pers(previous, PersistentIndex::Team) {
            return;
        }
        let mission = host.product_is_missionpack();
        if pers(current, PersistentIndex::Hits) > pers(previous, PersistentIndex::Hits) {
            let packed = pers(current, PersistentIndex::AttackeeArmor);
            let (armor, health) = attackee_packed(packed, packed);
            if mission && high_armor_hit(armor) {
                host.start_local_sound(
                    MissionPlayerStateSound::HitSoundHighArmor.name(),
                    LOCAL_SOUND,
                );
            } else if mission && (armor != 0 || health > 100) {
                host.start_local_sound(
                    MissionPlayerStateSound::HitSoundLowArmor.name(),
                    LOCAL_SOUND,
                );
            } else {
                host.start_local_sound(PlayerStateSound::HitSound.name(), LOCAL_SOUND);
            }
        } else if pers(current, PersistentIndex::Hits) < pers(previous, PersistentIndex::Hits) {
            host.start_local_sound(PlayerStateSound::HitTeamSound.name(), LOCAL_SOUND);
        }
        if current.health < previous.health.wrapping_sub(1) && current.health > 0 {
            host.pain_event(current.health);
        }
        if self.intermission_started {
            return;
        }
        let mut rewarded = false;
        let changed = |index: PersistentIndex| pers(current, index) != pers(previous, index);
        if changed(PersistentIndex::Captures) {
            self.push_reward_entry(ClientReward {
                sound: host.sound_asset(PlayerStateSound::CaptureAwardSound),
                shader: host.medal_shader(RewardMedal::MedalCapture),
                count: pers(current, PersistentIndex::Captures),
            });
            rewarded = true;
        }
        if changed(PersistentIndex::ImpressiveCount) {
            let sound = if mission && pers(current, PersistentIndex::ImpressiveCount) == 1 {
                host.mission_sound_asset(MissionPlayerStateSound::FirstImpressiveSound)
            } else {
                host.sound_asset(PlayerStateSound::ImpressiveSound)
            };
            self.push_reward_entry(ClientReward {
                sound,
                shader: host.medal_shader(RewardMedal::MedalImpressive),
                count: pers(current, PersistentIndex::ImpressiveCount),
            });
            rewarded = true;
        }
        if changed(PersistentIndex::ExcellentCount) {
            let sound = if mission && pers(current, PersistentIndex::ExcellentCount) == 1 {
                host.mission_sound_asset(MissionPlayerStateSound::FirstExcellentSound)
            } else {
                host.sound_asset(PlayerStateSound::ExcellentSound)
            };
            self.push_reward_entry(ClientReward {
                sound,
                shader: host.medal_shader(RewardMedal::MedalExcellent),
                count: pers(current, PersistentIndex::ExcellentCount),
            });
            rewarded = true;
        }
        if changed(PersistentIndex::GauntletFragCount) {
            let sound = if mission && pers(previous, PersistentIndex::GauntletFragCount) == 1 {
                host.mission_sound_asset(MissionPlayerStateSound::FirstHumiliationSound)
            } else {
                host.sound_asset(PlayerStateSound::HumiliationSound)
            };
            self.push_reward_entry(ClientReward {
                sound,
                shader: host.medal_shader(RewardMedal::MedalGauntlet),
                count: pers(current, PersistentIndex::GauntletFragCount),
            });
            rewarded = true;
        }
        if changed(PersistentIndex::DefendCount) {
            self.push_reward_entry(ClientReward {
                sound: host.sound_asset(PlayerStateSound::DefendSound),
                shader: host.medal_shader(RewardMedal::MedalDefend),
                count: pers(current, PersistentIndex::DefendCount),
            });
            rewarded = true;
        }
        if changed(PersistentIndex::AssistCount) {
            self.push_reward_entry(ClientReward {
                sound: host.sound_asset(PlayerStateSound::AssistSound),
                shader: host.medal_shader(RewardMedal::MedalAssist),
                count: pers(current, PersistentIndex::AssistCount),
            });
            rewarded = true;
        }
        if changed(PersistentIndex::PlayerEvents) {
            let changed_bits = pers(current, PersistentIndex::PlayerEvents)
                ^ pers(previous, PersistentIndex::PlayerEvents);
            if changed_bits & 1 != 0 {
                host.start_local_sound(PlayerStateSound::DeniedSound.name(), ANNOUNCER);
            } else if changed_bits & 2 != 0 {
                host.start_local_sound(PlayerStateSound::HumiliationSound.name(), ANNOUNCER);
            } else if changed_bits & 4 != 0 {
                host.start_local_sound(PlayerStateSound::HolyShitSound.name(), ANNOUNCER);
            }
            rewarded = true;
        }
        let flag_powerups = [PW_REDFLAG, PW_BLUEFLAG, PW_NEUTRALFLAG];
        if statics.game_type >= GameType::Team as i32
            && flag_powerups.iter().any(|p| {
                current.powerups[*p as usize] != previous.powerups[*p as usize]
                    && current.powerups[*p as usize] != 0
            })
        {
            host.start_local_sound(PlayerStateSound::YouHaveFlagSound.name(), ANNOUNCER);
        }
        if !rewarded
            && self.warmup == 0
            && changed(PersistentIndex::Rank)
            && statics.game_type < GameType::Team as i32
        {
            let rank = pers(current, PersistentIndex::Rank);
            if rank == 0 {
                host.add_buffered_sound(PlayerStateSound::TakenLeadSound.name());
            } else if rank == RANK_TIE {
                host.add_buffered_sound(PlayerStateSound::TiedLeadSound.name());
            } else if pers(previous, PersistentIndex::Rank) & !RANK_TIE == 0 {
                host.add_buffered_sound(PlayerStateSound::LostLeadSound.name());
            }
        }
        if statics.timelimit > 0 {
            let msec = self.time.wrapping_sub(statics.level_start_time);
            // TS sudden-death threshold `(timelimit*60 + 2)*1000`; the
            // `timelimit_msec(4, _)` helper computes `(timelimit+2)*60*1000`
            // and disagrees (flagged in the wave report), so this branch
            // uses the TS expression directly.
            let sudden_death = statics
                .timelimit
                .wrapping_mul(60)
                .wrapping_add(2)
                .wrapping_mul(1000);
            if self.timelimit_warnings & 4 == 0 && msec > sudden_death {
                self.timelimit_warnings |= 7;
                host.start_local_sound(PlayerStateSound::SuddenDeathSound.name(), ANNOUNCER);
            } else if self.timelimit_warnings & 2 == 0
                && msec > timelimit_msec(2, statics.timelimit)
            {
                self.timelimit_warnings |= 3;
                host.start_local_sound(PlayerStateSound::OneMinuteSound.name(), ANNOUNCER);
            } else if statics.timelimit > 5
                && self.timelimit_warnings & 1 == 0
                && msec > timelimit_msec(1, statics.timelimit)
            {
                self.timelimit_warnings |= 1;
                host.start_local_sound(PlayerStateSound::FiveMinuteSound.name(), ANNOUNCER);
            }
        }
        if statics.fraglimit > 0 && statics.game_type < GameType::Ctf as i32 {
            if self.fraglimit_warnings & 4 == 0
                && statics.scores1 == fraglimit_score(4, statics.fraglimit)
            {
                self.fraglimit_warnings |= 7;
                host.add_buffered_sound(PlayerStateSound::OneFragSound.name());
            } else if statics.fraglimit > 2
                && self.fraglimit_warnings & 2 == 0
                && statics.scores1 == fraglimit_score(2, statics.fraglimit)
            {
                self.fraglimit_warnings |= 3;
                host.add_buffered_sound(PlayerStateSound::TwoFragSound.name());
            } else if statics.fraglimit > 3
                && self.fraglimit_warnings & 1 == 0
                && statics.scores1 == fraglimit_score(1, statics.fraglimit)
            {
                self.fraglimit_warnings |= 1;
                host.add_buffered_sound(PlayerStateSound::ThreeFragSound.name());
            }
        }
    }

    /// `transitionPlayerState` full glue (`PlayerStateRuntime.
    /// transitionPlayerState` in `player-state.ts`): damage feedback,
    /// respawn bookkeeping (spawn count + `map_restart`), gated local
    /// sounds, ammo check, event dispatch, and the duck delta. Sets
    /// `duck_change`/`duck_time` on a viewheight change and returns
    /// `true` there (mirroring that TS branch).
    ///
    /// `client_num_changed` mirrors the TS `clientNum` check: it sets
    /// the teleport flag, and the caller must then pass `current` as
    /// `previous` (TS `Object.assign(previous, current.copy())`) so
    /// the diff checks below no-op.
    #[allow(clippy::too_many_arguments)]
    pub fn transition_full<H: PlayerStateHost>(
        &mut self,
        host: &mut H,
        current_events: &PlayerStateEventSnapshot,
        previous_events: &PlayerStateEventSnapshot,
        current_persist: &PlayerStatePersistSnapshot,
        previous_persist: &PlayerStatePersistSnapshot,
        statics: &PlayerStateStaticSnapshot,
        client_num_changed: bool,
        damage_current_event: i32,
        damage_previous_event: i32,
        damage_yaw: i32,
        damage_pitch: i32,
        damage_count: i32,
        health: i32,
        server_time: i32,
        spawn_count_changed: bool,
        weapon: i32,
        pm_type: i32,
        ammos: &[(i32, bool)],
        viewheight: i32,
        previous_viewheight: i32,
    ) -> bool {
        if client_num_changed {
            self.this_frame_teleport = true;
        }
        if damage_current_event != damage_previous_event && damage_count != 0 {
            self.damage_feedback(damage_yaw, damage_pitch, damage_count, health, server_time);
        }
        if spawn_count_changed {
            self.apply_respawn(weapon);
        }
        if self.map_restart {
            self.apply_respawn(weapon);
            self.map_restart = false;
        }
        let team = current_persist.persistant[PersistentIndex::Team as usize];
        if pm_type != PM_INTERMISSION && team != Team::Spectator as i32 {
            self.check_local_sounds(host, current_persist, previous_persist, statics);
        }
        self.check_ammo(host, ammos);
        self.check_playerstate_events(host, current_events, previous_events);
        if viewheight != previous_viewheight {
            self.duck_change = f(viewheight.wrapping_sub(previous_viewheight) as f64);
            self.duck_time = self.time;
            true
        } else {
            false
        }
    }
}

/// Snapshot view of a `SourcePlayerState` queue (`externalEvent`,
/// `eventSequence`, `events[2]`, `eventParms[2]`).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct PlayerStateEventSnapshot {
    pub external_event: i32,
    pub external_event_parm: i32,
    pub event_sequence: i32,
    pub events: [i32; 2],
    pub event_parms: [i32; 2],
}

impl PlayerStateEventSnapshot {
    pub fn new(
        external_event: i32,
        external_event_parm: i32,
        event_sequence: i32,
        events: [i32; 2],
        event_parms: [i32; 2],
    ) -> Self {
        Self {
            external_event,
            external_event_parm,
            event_sequence,
            events,
            event_parms,
        }
    }
}

/// Snapshot view of a `SourcePlayerState` persist/powerup/health slice
/// (`persistant[16]`, `powerups[16]`, `health` in `player-state.ts`)
/// for `check_local_sounds` / `transition_full`. Indexed via
/// `crate::PersistentIndex`; flag powerups via `q3_team_scoring::PW_*`.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct PlayerStatePersistSnapshot {
    pub persistant: [i32; 16],
    pub powerups: [i32; 16],
    pub health: i32,
}

impl PlayerStatePersistSnapshot {
    pub fn new(persistant: [i32; 16], powerups: [i32; 16], health: i32) -> Self {
        Self {
            persistant,
            powerups,
            health,
        }
    }
}

/// Static-state slice (`ClientGameStaticState` in `state.ts`) read by
/// `check_local_sounds`: game type, limits, score, and level clock.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct PlayerStateStaticSnapshot {
    pub game_type: i32,
    pub timelimit: i32,
    pub fraglimit: i32,
    pub scores1: i32,
    pub level_start_time: i32,
}

impl PlayerStateStaticSnapshot {
    pub fn new(
        game_type: i32,
        timelimit: i32,
        fraglimit: i32,
        scores1: i32,
        level_start_time: i32,
    ) -> Self {
        Self {
            game_type,
            timelimit,
            fraglimit,
            scores1,
            level_start_time,
        }
    }
}

fn angle_forward(pitch_degrees: f64, yaw_degrees: f64) -> [f64; 3] {
    // Source-local view basis: yaw around z, pitch around y.
    let yaw = f(f(pitch_degrees) * f(std::f64::consts::PI) / 180.0);
    let _ = yaw;
    let yr = f(f(yaw_degrees) * f(std::f64::consts::PI) / 180.0);
    let pr = f(f(pitch_degrees) * f(std::f64::consts::PI) / 180.0);
    [
        f(f(f(yr).cos()) * f(f(pr).cos())),
        f(f(f(yr).sin()) * f(f(pr).cos())),
        f(-f(f(pr).sin())),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    struct DummyHost;
    impl PlayerStateHost for DummyHost {
        fn start_local_sound(&mut self, _sound: &str, _channel: i32) {}
        fn add_buffered_sound(&mut self, _sound: &str) {}
        fn entity_event(&mut self, _event: i32, _parm: i32) {}
        fn show_miss(&self) -> bool {
            false
        }
        fn print(&mut self, _text: &str) {}
        fn weapon_hud_warning(&self) -> Option<&'static str> {
            None
        }
    }

    #[test]
    fn transition_player_state_applies_respawn_with_weapon() {
        let mut rt = PlayerStateRuntime::new();
        rt.time = 4321;
        let mut host = DummyHost;
        let snap = PlayerStateEventSnapshot::default();
        let changed = rt.transition_player_state(
            &mut host, &snap, &snap, 0, 0, 0, 0, 0, 100, 5, 4321, true, 26, 12,
        );
        assert!(changed);
        assert!(rt.this_frame_teleport);
        assert_eq!(rt.weapon_select_time, 4321);
        assert_eq!(rt.weapon_select, 5);
    }
}
