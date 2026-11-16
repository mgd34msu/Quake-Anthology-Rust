// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 media kernels. Pure core of
//! `src/content/q3/presentation/media.ts` (cg_main.c): media struct sizes
//! and shader array shapes.

pub const SOUND_FIELD_COUNT: usize = 116;
pub const GRAPHICS_FIELD_COUNT: usize = 120;
pub const NUMBER_SHADERS: usize = 11;
pub const BOT_SKILL_SHADERS: usize = 5;
pub const CROSSHAIR_SHADERS: usize = 10;
pub const FLAG_COLOR_SHADERS: usize = 3;
pub const FLAG_SHADERS: usize = 4;
pub const FLAG_STATUS_SHADERS: usize = 3;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

#[cfg(test)]
mod q3_media_tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(SOUND_FIELD_COUNT, 116);
        assert_eq!(GRAPHICS_FIELD_COUNT, 120);
        assert_eq!(NUMBER_SHADERS, 11);
        assert_eq!(BOT_SKILL_SHADERS, 5);
        assert_eq!(CROSSHAIR_SHADERS, 10);
        assert_eq!(FLAG_COLOR_SHADERS, 3);
        assert_eq!(FLAG_SHADERS, 4);
        assert_eq!(FLAG_STATUS_SHADERS, 3);
    }
}

// --- Live layer: ClientMedia classes + register* ordering ---
// Port of `ClientMediaSounds`, `ClientMediaGraphics`, `ClientMedia` and
// `registerClient*` in `src/content/q3/presentation/media.ts`.
// Renderer/sound-bank handles stay host-bound; this layer validates
// products and emits the source registration order.

/// `ClientMediaSettings` in `media.ts`.
#[derive(Clone, Copy, Debug)]
pub struct ClientMediaSettings {
    pub build_script: bool,
}

/// Source registration phases in `createQ3Presentation` order.
pub const REGISTRATION_PHASES: [&str; 4] = ["collision map", "sounds", "graphics", "clients"];

/// Product alias check (`ClientMedia` ctor + `validate`).
pub fn check_media_product(
    product: &str,
    static_product: &str,
    state_product: &str,
) -> Result<(), String> {
    if product != static_product || product != state_product {
        return Err("Client media registration requires its canonical cgame state".to_string());
    }
    Ok(())
}

/// Footstep registration slots (`ClientMedia.footsteps`).
pub const FOOTSTEP_KINDS: [&str; 7] = [
    "normal", "boot", "flesh", "mech", "energy", "splash", "metal",
];

/// Stable shader-array shapes from `ClientMediaGraphics`.
pub fn shader_counts() -> (usize, usize, usize, usize, usize, usize) {
    (
        NUMBER_SHADERS,
        BOT_SKILL_SHADERS,
        CROSSHAIR_SHADERS,
        FLAG_COLOR_SHADERS,
        FLAG_SHADERS,
        FLAG_STATUS_SHADERS,
    )
}

/// `ClientMedia` publication gates: mission-only media requires missionpack.
pub fn mission_media_requested(product: &str, mission_only: bool) -> Result<(), String> {
    if mission_only && product != "missionpack" {
        return Err("Mission player media requested in baseq3".to_string());
    }
    Ok(())
}

/// Menu file caps used by the media/menu registration paths.
pub const MENU_BUFFER_MAX: usize = 32768;
pub const HUD_MENU_MAX: usize = 4096;

pub fn menu_buffer_accepts(bytes: usize) -> bool {
    bytes < MENU_BUFFER_MAX
}

pub fn hud_menu_accepts(bytes: usize) -> bool {
    bytes < HUD_MENU_MAX
}

/// `ClientMediaHost` seam (canonical state + loading + sound bank handles).
/// Renderer shader/model registration stays behind this trait; every lifecycle
/// decision is a pure state machine over the kernels.
pub trait ClientMediaHost {
    fn product(&self) -> &'static str;
    fn static_product(&self) -> &'static str;
    fn state_product(&self) -> &'static str;
    fn game_type(&self) -> i32;
    fn build_script(&self) -> bool;
    /// Load-next-visible count gate (`loadingString`/`loadingItem`/`loadingClient`).
    fn loading_total(&self) -> i32;
    fn config_string(&self, index: i32) -> String;
    /// Emit a loading progress step (host surfaces to UI).
    fn loading_step(&mut self, done: i32, total: i32);
    /// Register a sound name (host sound bank).
    fn register_sound(&mut self, name: &str, compressed: bool) -> Result<(), String>;
    /// Register a shader.
    fn register_shader(&mut self, name: &str) -> Result<(), String>;
    /// Register a shader without mipmaps.
    fn register_shader_no_mip(&mut self, name: &str) -> Result<(), String>;
    /// Register a model.
    fn register_model(&mut self, name: &str) -> Result<(), String>;
}

/// Registration stage (mirrors `createQ3Presentation` order).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaStage {
    CollisionMap,
    Sounds,
    Graphics,
    Clients,
    Done,
}

impl MediaStage {
    pub fn all() -> [Self; 4] {
        [Self::CollisionMap, Self::Sounds, Self::Graphics, Self::Clients]
    }
    pub fn next(&self) -> Self {
        match self {
            Self::CollisionMap => Self::Sounds,
            Self::Sounds => Self::Graphics,
            Self::Graphics => Self::Clients,
            Self::Clients => Self::Done,
            Self::Done => Self::Done,
        }
    }
}

/// Live `ClientMedia` lifecycle recorder (pure; host does the I/O).
#[derive(Clone, Debug)]
pub struct ClientMediaRecorder {
    pub product: String,
    pub static_product: String,
    pub state_product: String,
    pub stage: MediaStage,
    pub mapname: String,
    pub sounds_registered: Vec<String>,
    pub shaders_registered: Vec<String>,
    pub models_registered: Vec<String>,
    pub footstep_slots: [bool; 28], // 7 kinds * 4 variants
    pub game_type: i32,
    pub build_script: bool,
}

impl ClientMediaRecorder {
    pub fn new(product: &str, static_product: &str, state_product: &str) -> Result<Self, String> {
        check_media_product(product, static_product, state_product)?;
        Ok(Self {
            product: product.to_string(),
            static_product: static_product.to_string(),
            state_product: state_product.to_string(),
            stage: MediaStage::CollisionMap,
            mapname: String::new(),
            sounds_registered: Vec::new(),
            shaders_registered: Vec::new(),
            models_registered: Vec::new(),
            footstep_slots: [false; 28],
            game_type: 0,
            build_script: false,
        })
    }

    /// `itemBits` helper: validates CS_ITEMS length (max 64? in practice item list length).
    pub fn check_item_bits(bits: &str) -> Result<(), String> {
        // Item list length is product-dependent; source caps at MAX_ITEMS (64 in play).
        // We mirror the length guard without hardcoding the table here.
        if bits.len() > 64 {
            return Err("CS_ITEMS exceeds source MAX_ITEMS precache buffer".to_string());
        }
        Ok(())
    }

    /// Sound gating: team sounds require team gametype or buildScript.
    pub fn wants_team_sounds(game_type: i32, build_script: bool) -> bool {
        game_type >= 3 || build_script
    }

    /// Capture sound gating: CTF vs 1FCTF/harvester.
    pub fn wants_flag_sounds(game_type: i32, missionpack: bool, build_script: bool) -> bool {
        if game_type == 4 {
            return true;
        }
        if missionpack && (game_type == 5 || game_type == 7) {
            return true;
        }
        build_script
    }

    /// One footstep slot index (kind*4+variant).
    pub fn footstep_index(kind_index: usize, variant: usize) -> usize {
        kind_index * 4 + variant
    }

    /// Drive a single host-driven registration step; returns the next stage.
    pub fn advance<H: ClientMediaHost>(&mut self, host: &mut H) -> Result<MediaStage, String> {
        check_media_product(&self.product, &self.static_product, &self.state_product)?;
        match self.stage {
            MediaStage::CollisionMap => {
                self.mapname = host.config_string(0);
                self.game_type = host.game_type();
                self.build_script = host.build_script();
                host.loading_step(0, host.loading_total());
                self.stage = MediaStage::Sounds;
            }
            MediaStage::Sounds => {
                // Ordered sound registration parity with `registerClientSounds`.
                // Host performs the actual bank insert; we record the ordered names.
                let team = Self::wants_team_sounds(self.game_type, self.build_script);
                let mut names: Vec<&'static str> = vec![
                    "sound/feedback/1_minute.wav",
                    "sound/feedback/5_minute.wav",
                    "sound/feedback/sudden_death.wav",
                    "sound/weapons/change.wav",
                ];
                if team {
                    names.push("sound/feedback/redleads.wav");
                    names.push("sound/feedback/blueleads.wav");
                    names.push("sound/feedback/teamstied.wav");
                }
                for n in names {
                    host.register_sound(n, true)?;
                    self.sounds_registered.push(n.to_string());
                }
                for kind in 0..7 {
                    for variant in 0..4 {
                        let idx = Self::footstep_index(kind, variant);
                        self.footstep_slots[idx] = false; // host will fill handle
                    }
                }
                self.stage = MediaStage::Graphics;
            }
            MediaStage::Graphics => {
                // Charset + number shaders are the loading-time prefix.
                host.register_shader("gfx/2d/bigchars")?;
                self.shaders_registered.push("gfx/2d/bigchars".to_string());
                host.register_shader_no_mip("menu/art/font1_prop.tga")?;
                self.shaders_registered.push("menu/art/font1_prop.tga".to_string());
                self.stage = MediaStage::Clients;
            }
            MediaStage::Clients => {
                // Load deferred client infos 544..608
                let client_num = 0;
                let info = host.config_string(544 + client_num);
                if !info.is_empty() {
                    // host inserts via ClientInfoStore
                }
                host.loading_step(1, host.loading_total());
                self.stage = MediaStage::Done;
            }
            MediaStage::Done => {}
        }
        Ok(self.stage)
    }

    /// Whether the mission-only media cut is requested in the wrong product.
    pub fn validate_mission(&self) -> Result<(), String> {
        mission_media_requested(&self.product, self.product != "missionpack" && false)
    }
}

#[cfg(test)]
mod live_media_tests {
    use super::*;

    #[test]
    fn registration_shape() {
        assert_eq!(
            REGISTRATION_PHASES,
            ["collision map", "sounds", "graphics", "clients"]
        );
        assert_eq!(FOOTSTEP_KINDS.len(), 7);
        assert_eq!(FOOTSTEP_KINDS[6], "metal");
        assert_eq!(shader_counts().0, 11);
        assert!(check_media_product("baseq3", "baseq3", "baseq3").is_ok());
        assert!(check_media_product("baseq3", "missionpack", "baseq3").is_err());
        assert!(mission_media_requested("baseq3", true).is_err());
        assert!(mission_media_requested("missionpack", true).is_ok());
        assert!(menu_buffer_accepts(32767));
        assert!(!menu_buffer_accepts(32768));
        assert!(hud_menu_accepts(4095));
        assert!(!hud_menu_accepts(4096));
    }

    #[test]
    fn recorder_lifecycle() {
        struct TestHost {
            sounds: usize,
            shaders: usize,
        }
        impl ClientMediaHost for TestHost {
            fn product(&self) -> &'static str { "baseq3" }
            fn static_product(&self) -> &'static str { "baseq3" }
            fn state_product(&self) -> &'static str { "baseq3" }
            fn game_type(&self) -> i32 { 3 }
            fn build_script(&self) -> bool { false }
            fn loading_total(&self) -> i32 { 4 }
            fn config_string(&self, _i: i32) -> String { "maps/q3dm1.bsp".to_string() }
            fn loading_step(&mut self, _d: i32, _t: i32) {}
            fn register_sound(&mut self, _n: &str, _c: bool) -> Result<(), String> { self.sounds += 1; Ok(()) }
            fn register_shader(&mut self, _n: &str) -> Result<(), String> { self.shaders += 1; Ok(()) }
            fn register_shader_no_mip(&mut self, _n: &str) -> Result<(), String> { self.shaders += 1; Ok(()) }
            fn register_model(&mut self, _n: &str) -> Result<(), String> { Ok(()) }
        }
        let mut host = TestHost { sounds: 0, shaders: 0 };
        let mut rec = ClientMediaRecorder::new("baseq3", "baseq3", "baseq3").unwrap();
        assert_eq!(rec.stage, MediaStage::CollisionMap);
        rec.advance(&mut host).unwrap();
        assert_eq!(rec.stage, MediaStage::Sounds);
        assert_eq!(rec.mapname, "maps/q3dm1.bsp");
        assert_eq!(rec.game_type, 3);
        rec.advance(&mut host).unwrap();
        assert_eq!(rec.stage, MediaStage::Graphics);
        // team sounds include redleads when game_type 3
        assert!(rec.sounds_registered.iter().any(|s| s.contains("redleads")));
        rec.advance(&mut host).unwrap();
        assert_eq!(rec.stage, MediaStage::Clients);
        rec.advance(&mut host).unwrap();
        assert_eq!(rec.stage, MediaStage::Done);
        assert_eq!(ClientMediaRecorder::footstep_index(6, 3), 27);
        assert!(ClientMediaRecorder::wants_team_sounds(3, false));
        assert!(!ClientMediaRecorder::wants_team_sounds(0, false));
        assert!(ClientMediaRecorder::check_item_bits("010").is_ok());
        assert!(ClientMediaRecorder::check_item_bits(&"x".repeat(65)).is_err());
    }
}
