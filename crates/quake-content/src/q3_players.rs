// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 player presentation kernels. Pure core of
//! `src/content/q3/presentation/players.ts` (cg_players.c): custom sound
//! names, qpath, color bits, sphere angles, and powerup visibility.

pub const MASK_PLAYERSOLID: i32 = 1 | 0x10000 | 0x200_0000;
pub const MASK_WATER: i32 = 8 | 16 | 32;
pub const EF_DEAD: i32 = 1;
pub const EF_KAMIKAZE: i32 = 0x200;
pub const QPATH_MAX: usize = 63;
pub const SPHERE_BYTES: i32 = 255;

/// Ordered custom sound names.
pub const CUSTOM_SOUND_NAMES: &[&str] = &[
    "*death1.wav",
    "*death2.wav",
    "*death3.wav",
    "*jump1.wav",
    "*pain25_1.wav",
    "*pain50_1.wav",
    "*pain75_1.wav",
    "*pain100_1.wav",
    "*falling1.wav",
    "*gasp.wav",
    "*drown.wav",
    "*fall1.wav",
    "*taunt.wav",
];

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// qpath: first 63 chars.
pub fn qpath(value: &str) -> String {
    value.chars().take(QPATH_MAX).collect()
}

/// Player color from a 1..=7 bit value, else white.
pub fn player_color(bits: i32) -> [f64; 3] {
    if bits < 1 || bits > 7 {
        [1.0, 1.0, 1.0]
    } else {
        [
            if (bits & 4) != 0 { 1.0 } else { 0.0 },
            if (bits & 2) != 0 { 1.0 } else { 0.0 },
            if (bits & 1) != 0 { 1.0 } else { 0.0 },
        ]
    }
}

/// Sphere effect angle: byte-cycled time over the divisor.
pub fn sphere_angle(time: i32, divisor: i32) -> f64 {
    f(f(f(
        ((time / divisor) & SPHERE_BYTES) as f64 * f(std::f64::consts::PI * 2.0)
    )) / 255.0)
}

/// Regen shader visible on the second 100ms tick of each second.
pub fn regen_visible(time: i32) -> bool {
    (time / 100) % 10 == 1
}

/// New-animation speed scale by haste.
pub fn animation_speed(haste: bool) -> f64 {
    if haste {
        1.5
    } else {
        1.0
    }
}

#[cfg(test)]
mod q3_players_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(MASK_PLAYERSOLID, 1 | 0x10000 | 0x2000000);
        assert_eq!(MASK_WATER, 56);
        assert_eq!(EF_KAMIKAZE, 0x200);
        assert_eq!(CUSTOM_SOUND_NAMES.len(), 13);
        assert_eq!(CUSTOM_SOUND_NAMES[0], "*death1.wav");
        assert_eq!(CUSTOM_SOUND_NAMES[12], "*taunt.wav");
        assert_eq!(QPATH_MAX, 63);
    }

    #[test]
    fn helpers() {
        assert_eq!(qpath("abc"), "abc");
        assert_eq!(qpath(&"x".repeat(100)).len(), 63);
        assert_eq!(player_color(0), [1.0, 1.0, 1.0]);
        assert_eq!(player_color(8), [1.0, 1.0, 1.0]);
        assert_eq!(player_color(4), [1.0, 0.0, 0.0]);
        assert_eq!(player_color(3), [0.0, 1.0, 1.0]);
        assert_eq!(sphere_angle(0, 10), 0.0);
        assert!(sphere_angle(2550, 10) > 0.0);
        assert!(regen_visible(100));
        assert!(regen_visible(1100));
        assert!(!regen_visible(200));
        assert_eq!(animation_speed(true), 1.5);
        assert_eq!(animation_speed(false), 1.0);
    }
}

// --- Live layer: ClientInfoStore / PlayerPresenter ---
// Port of `ClientInfoStore` and `PlayerPresenter` in
// `src/content/q3/presentation/players.ts` over the pure kernels above.
// Renderer/output hooks stay host-bound.

/// `ClientInfoStore` canonical slots (`players.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientInfoStore {
    pub slots: Vec<String>,
    pub valid: Vec<bool>,
    pub color1: Vec<i32>,
    pub color2: Vec<i32>,
    pub team: Vec<i32>,
    pub score: Vec<i32>,
    pub breath_puff_time: Vec<i32>,
}

impl ClientInfoStore {
    pub fn new(canonical: &[String]) -> Result<Self, String> {
        if canonical.len() != 64 {
            return Err("ClientInfoStore must use canonical cgs slots".to_string());
        }
        Ok(Self {
            slots: canonical.to_vec(),
            valid: vec![false; 64],
            color1: vec![7; 64],
            color2: vec![7; 64],
            team: vec![0; 64],
            score: vec![0; 64],
            breath_puff_time: vec![0; 64],
        })
    }

    pub fn canonical(&self, index: usize) -> &str {
        &self.slots[index]
    }

    pub fn client_info(&self, index: usize) -> Result<(&str, bool, i32), String> {
        if index >= 64 {
            return Err("Player index outside 64".to_string());
        }
        Ok((&self.slots[index], self.valid[index], self.team[index]))
    }

    pub fn new_client_info(&mut self, index: usize) -> Result<(), String> {
        if index >= 64 {
            return Err("Player index outside 64".to_string());
        }
        self.valid[index] = true;
        Ok(())
    }

    pub fn reset(&mut self) {
        for v in self.valid.iter_mut() {
            *v = false;
        }
    }
}

/// `ClientInfoSettings` in `players.ts`.
#[derive(Clone, Debug)]
pub struct ClientInfoSettings {
    pub game_type: i32,
    pub max_clients: i32,
    pub force_model: bool,
    pub defer_players: bool,
}

impl ClientInfoSettings {
    pub fn default_q3(game_type: i32, max_clients: i32) -> Self {
        Self {
            game_type,
            max_clients,
            force_model: false,
            defer_players: false,
        }
    }
}

/// Powerup shader decision (`addRefEntityWithPowerups` in `players.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PowerupPass {
    Base,
    InvisSolo,
    Quad,
    Regen,
    BattleSuit,
}

pub fn powerup_pass(powerups: i32, time: i32) -> Option<PowerupPass> {
    // Invisibility replaces all passes.
    if powerups & (1 << 3) != 0 {
        return Some(PowerupPass::InvisSolo);
    }
    if powerups & (1 << 4) != 0 {
        return Some(PowerupPass::Quad);
    }
    if powerups & (1 << 5) != 0 && regen_visible(time) {
        return Some(PowerupPass::Regen);
    }
    if powerups & (1 << 6) != 0 {
        return Some(PowerupPass::BattleSuit);
    }
    None
}

/// `PlayerPresenter` host seam: renderer/world stay behind.
pub trait PlayerPresenterHost {
    /// Reset one entity's presentation state (host entity store).
    fn reset_entity(&mut self, index: usize);
    /// Whether player models are deferred (`cg_deferPlayers`).
    fn defer_players(&self) -> bool;
    /// Load deferred models now (host resource loads).
    fn load_deferred(&mut self) -> Result<(), String>;
}

/// Deferred-loading queue entry (`deferredPlayerLoading`).
#[derive(Clone, Debug, PartialEq)]
pub struct DeferredLoad {
    pub client: i32,
    pub info_len: usize,
}

/// Presenter extension: deferred queue + spectator string + water/sphere state.
pub struct PlayerPresenterExtended {
    pub deferred: Vec<DeferredLoad>,
    pub deferred_loading: i32,
    pub spectator_list: String,
    pub spectator_len: i32,
    pub breath_puff: Vec<i32>,
}

impl PlayerPresenterExtended {
    pub fn new() -> Self {
        Self {
            deferred: Vec::new(),
            deferred_loading: 0,
            spectator_list: String::new(),
            spectator_len: 0,
            breath_puff: vec![0; 64],
        }
    }

    /// Build the spectator string (max 1023 chars, `name + 5 spaces`).
    pub fn build_spectator_string(&mut self, names: &[String], teams: &[i32]) -> String {
        self.spectator_list.clear();
        for (i, name) in names.iter().enumerate() {
            if i >= 64 {
                break;
            }
            if teams.get(i).copied().unwrap_or(0) == 3 /* TEAM_SPECTATOR */ {
                self.spectator_list.push_str(name);
                self.spectator_list.push_str("     ");
                if self.spectator_list.len() > 1023 {
                    self.spectator_list.truncate(1023);
                    break;
                }
            }
        }
        if self.spectator_list.len() != self.spectator_len as usize {
            self.spectator_len = self.spectator_list.len() as i32;
        }
        self.spectator_list.clone()
    }

    /// Defer-load due after 10 draws (`CG_DrawOldScoreboard` threshold).
    pub fn deferred_due(&self) -> bool {
        self.deferred_loading > 10
    }

    /// Queue a player for deferred loading.
    pub fn queue_deferred(&mut self, client: i32, info_len: usize) {
        self.deferred.push(DeferredLoad { client, info_len });
        self.deferred_loading = self.deferred.len() as i32;
    }

    /// Drain deferred queue (host loads).
    pub fn drain(&mut self) -> Vec<DeferredLoad> {
        let out = std::mem::take(&mut self.deferred);
        self.deferred_loading = 0;
        out
    }

    /// Breath puff phase (time/100 & 1).
    pub fn breath_phase(time: i32) -> i32 {
        (time / 100) & 1
    }

    /// Powerup visibility mask for `addRefEntityWithPowerups`.
    pub fn powerup_visible_mask(powerups: i32, time: i32) -> i32 {
        match powerup_pass(powerups, time) {
            Some(PowerupPass::InvisSolo) => 1,
            Some(PowerupPass::Quad) => 2,
            Some(PowerupPass::Regen) => 4,
            Some(PowerupPass::BattleSuit) => 8,
            Some(PowerupPass::Base) | None => 0,
        }
    }
}

/// `PlayerPresenter` decisions over the pure kernels.
pub struct PlayerPresenter {
    pub time: i32,
    pub rendering_third_person: bool,
}

impl PlayerPresenter {
    pub fn new(time: i32, rendering_third_person: bool) -> Self {
        Self {
            time,
            rendering_third_person,
        }
    }

    /// `resetPlayerEntity` timing: error time clears, lerp snaps to trajectory.
    pub fn reset_error_time() -> i32 {
        -99999
    }

    /// Shadow plane placement: trace fractions gate visibility.
    pub fn shadow_plane(fraction: f64, solid_clear: bool) -> Option<f64> {
        if !solid_clear || fraction == 1.0 {
            None
        } else {
            Some(fraction + 1.0)
        }
    }

    /// Splash gate: point contents below the feet.
    pub fn splash_visible(contents_below: i32, contents_above: i32) -> bool {
        (contents_below & MASK_WATER) != 0 && (contents_above & (1 | MASK_WATER)) == 0
    }

    /// Haste trail gate on run/back animations.
    pub fn haste_trail_wanted(animation_number: i32) -> bool {
        // animationNumber & ~128 equals LEGS_RUN(24) or LEGS_BACK(25) in source; test via raw values.
        let animation = animation_number & !128;
        animation == 24 || animation == 25
    }
}

// --- Player presenter frame orchestration ---
// Port of the `PlayerPresenter` per-frame decisions in
// `src/content/q3/presentation/players.ts` (`addRefEntityWithPowerups`,
// `player`, `lightVerts` gating) over the kernels above. Renderer
// hooks stay host-bound; the bundle below is real.

/// Custom sound slot for a `*`-prefixed name (`customSound`).
pub fn custom_sound_index(name: &str) -> Option<usize> {
    CUSTOM_SOUND_NAMES.iter().position(|n| *n == name)
}

/// Per-frame player presentation outcome.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerFrameDecision {
    pub powerup_pass: Option<PowerupPass>,
    pub shadow_plane: Option<f64>,
    pub splash: bool,
    pub haste_trail: bool,
    pub sphere_phase: i32,
    pub custom_sound: Option<usize>,
}

/// `player` frame bundle: powerup pass, shadow plane, splash, haste
/// trail, breath/sphere phase and custom sound slot.
pub fn player_frame_decision(
    powerups: i32,
    time: i32,
    shadow_fraction: f64,
    shadow_solid_clear: bool,
    contents_below: i32,
    contents_above: i32,
    animation_number: i32,
    custom_sounds: &[String],
) -> PlayerFrameDecision {
    PlayerFrameDecision {
        powerup_pass: powerup_pass(powerups, time),
        shadow_plane: PlayerPresenter::shadow_plane(shadow_fraction, shadow_solid_clear),
        splash: PlayerPresenter::splash_visible(contents_below, contents_above),
        haste_trail: PlayerPresenter::haste_trail_wanted(animation_number),
        sphere_phase: PlayerPresenterExtended::breath_phase(time),
        custom_sound: custom_sounds.iter().find_map(|name| custom_sound_index(name)),
    }
}

#[cfg(test)]
mod live_layer_player_tests {
    use super::*;

    #[test]
    fn store_canonical() {
        let slots = vec!["".to_string(); 64];
        let mut store = ClientInfoStore::new(&slots).unwrap();
        assert!(store.new_client_info(3).is_ok());
        let (_, valid, _) = store.client_info(3).unwrap();
        assert!(valid);
        assert!(ClientInfoStore::new(&slots[..63].to_vec()).is_err());
        assert!(store.client_info(64).is_err());
        store.reset();
        let (_, valid, _) = store.client_info(3).unwrap();
        assert!(!valid);
    }

    #[test]
    fn presenter_decisions() {
        assert_eq!(PlayerPresenter::reset_error_time(), -99999);
        assert_eq!(powerup_pass(1 << 3, 0), Some(PowerupPass::InvisSolo));
        assert_eq!(powerup_pass(1 << 4, 0), Some(PowerupPass::Quad));
        assert_eq!(powerup_pass(1 << 5, 100), Some(PowerupPass::Regen));
        assert_eq!(powerup_pass(1 << 5, 200), None);
        assert_eq!(PlayerPresenter::shadow_plane(1.0, true), None);
        assert!(PlayerPresenter::shadow_plane(0.5, true).is_some());
        assert!(PlayerPresenter::splash_visible(8, 0));
        assert!(!PlayerPresenter::splash_visible(0, 0));
        assert!(PlayerPresenter::haste_trail_wanted(24));
        assert!(PlayerPresenter::haste_trail_wanted(25 + 128));
        assert!(!PlayerPresenter::haste_trail_wanted(22));
        let settings = ClientInfoSettings::default_q3(0, 64);
        assert!(!settings.defer_players);
        // extended presenter
        let mut ext = PlayerPresenterExtended::new();
        let names = vec!["Alice".to_string(), "Bob".to_string(), "Spec".to_string()];
        let teams = vec![1, 2, 3];
        let list = ext.build_spectator_string(&names, &teams);
        assert!(list.contains("Spec"));
        ext.queue_deferred(1, 5);
        assert!(!ext.deferred_due());
        for _ in 0..11 { ext.queue_deferred(2, 5); }
        assert!(ext.deferred_due());
        assert_eq!(ext.drain().len(), 12);
        assert_eq!(PlayerPresenterExtended::breath_phase(150), 1);
        assert_eq!(PlayerPresenterExtended::powerup_visible_mask(1<<3, 0), 1);
    }
}
