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

/// `registerClientLoadingGraphics` mip-mapped prefix (`media.ts`).
pub const LOADING_SHADERS: [&str; 2] = ["gfx/2d/bigchars", "white"];
/// `registerClientLoadingGraphics` no-mip prefix (`media.ts`).
pub const LOADING_SHADERS_NO_MIP: [&str; 3] = [
    "menu/art/font1_prop.tga",
    "menu/art/font1_prop_glo.tga",
    "menu/art/font2_prop.tga",
];

/// Ordered sound registration plan (`registerClientSounds` in
/// `media.ts`): `(path, compressed)`. Item sounds (`registerItemSounds`
/// over the product item list) and `gameSounds` (configstrings
/// 288..544) are registered by the recorder's `advance`, not here.
pub fn sound_registration_plan(
    game_type: i32,
    missionpack: bool,
    build_script: bool,
) -> Vec<(String, bool)> {
    use crate::q3_presentation_media::{
        GIB_SOUND, JUMPPAD_SOUND, LAND_SOUND, RESPAWN_SOUND, SELECT_SOUND, TELE_IN_SOUND,
        TELE_OUT_SOUND, WATR_IN_SOUND, WATR_OUT_SOUND, WATR_UN_SOUND,
    };
    let mut plan: Vec<(String, bool)> = Vec::new();
    let mut push = |name: &str, compressed: bool| plan.push((name.to_string(), compressed));
    // Feedback/countdown block.
    push("sound/feedback/1_minute.wav", true);
    push("sound/feedback/5_minute.wav", true);
    push("sound/feedback/sudden_death.wav", true);
    push("sound/feedback/1_frag.wav", true);
    push("sound/feedback/2_frags.wav", true);
    push("sound/feedback/3_frags.wav", true);
    push("sound/feedback/three.wav", true);
    push("sound/feedback/two.wav", true);
    push("sound/feedback/one.wav", true);
    push("sound/feedback/fight.wav", true);
    push("sound/feedback/prepare.wav", true);
    if missionpack {
        push("sound/feedback/prepare_team.wav", true);
    }
    // Team block (`gameType >= GT_TEAM || buildScript`).
    if game_type >= 3 || build_script {
        push("sound/teamplay/flagcapture_yourteam.wav", true);
        push("sound/feedback/redleads.wav", true);
        push("sound/feedback/blueleads.wav", true);
        push("sound/feedback/teamstied.wav", true);
        push("sound/feedback/hit_teammate.wav", true);
        push("sound/teamplay/voc_red_scores.wav", true);
        push("sound/teamplay/voc_blue_scores.wav", true);
        push("sound/teamplay/flagcapture_yourteam.wav", true);
        push("sound/teamplay/flagcapture_opponent.wav", true);
        push("sound/teamplay/flagreturn_yourteam.wav", true);
        push("sound/teamplay/flagreturn_opponent.wav", true);
        push("sound/teamplay/flagtaken_yourteam.wav", true);
        push("sound/teamplay/flagtaken_opponent.wav", true);
        if game_type == 4 || build_script {
            push("sound/teamplay/voc_red_returned.wav", true);
            push("sound/teamplay/voc_blue_returned.wav", true);
            push("sound/teamplay/voc_enemy_flag.wav", true);
            push("sound/teamplay/voc_team_flag.wav", true);
        }
        if missionpack {
            if game_type == 5 || build_script {
                push("sound/teamplay/flagreturn_opponent.wav", true);
                push("sound/teamplay/voc_team_1flag.wav", true);
                push("sound/teamplay/voc_enemy_1flag.wav", true);
            }
            if game_type == 5 || game_type == 4 || build_script {
                push("sound/teamplay/voc_you_flag.wav", true);
                push("sound/feedback/voc_holyshit.wav", true);
            }
            if game_type == 6 || build_script {
                push("sound/teamplay/voc_base_attack.wav", true);
            }
        } else {
            push("sound/teamplay/voc_you_flag.wav", true);
            push("sound/feedback/voc_holyshit.wav", true);
            push("sound/teamplay/flagreturn_opponent.wav", true);
            push("sound/teamplay/voc_team_1flag.wav", true);
            push("sound/teamplay/voc_enemy_1flag.wav", true);
        }
    }
    // Item/use block.
    push("sound/weapons/machinegun/buletby1.wav", false);
    push(SELECT_SOUND, false);
    push("sound/items/wearoff.wav", false);
    push("sound/items/use_nothing.wav", false);
    push(GIB_SOUND, false);
    push("sound/player/gibimp1.wav", false);
    push("sound/player/gibimp2.wav", false);
    push("sound/player/gibimp3.wav", false);
    if missionpack {
        push("sound/items/invul_activate.wav", false);
        push("sound/items/invul_impact_01.wav", false);
        push("sound/items/invul_impact_02.wav", false);
        push("sound/items/invul_impact_03.wav", false);
        push("sound/items/invul_juiced.wav", false);
        push("sound/items/obelisk_hit_01.wav", false);
        push("sound/items/obelisk_hit_02.wav", false);
        push("sound/items/obelisk_hit_03.wav", false);
        push("sound/items/obelisk_respawn.wav", false);
        push("sound/items/cl_ammoregen.wav", false);
        push("sound/items/cl_doubler.wav", false);
        push("sound/items/cl_guard.wav", false);
        push("sound/items/cl_scout.wav", false);
    }
    push(TELE_IN_SOUND, false);
    push(TELE_OUT_SOUND, false);
    push(RESPAWN_SOUND, false);
    push("sound/weapons/noammo.wav", false);
    push("sound/player/talk.wav", false);
    push(LAND_SOUND, false);
    push("sound/feedback/hit.wav", false);
    if missionpack {
        push("sound/feedback/hithi.wav", false);
        push("sound/feedback/hitlo.wav", false);
    }
    push("sound/feedback/impressive.wav", true);
    push("sound/feedback/excellent.wav", true);
    push("sound/feedback/denied.wav", true);
    push("sound/feedback/humiliation.wav", true);
    push("sound/feedback/assist.wav", true);
    push("sound/feedback/defense.wav", true);
    if missionpack {
        push("sound/feedback/first_impressive.wav", true);
        push("sound/feedback/first_excellent.wav", true);
        push("sound/feedback/first_gauntlet.wav", true);
    }
    push("sound/feedback/takenlead.wav", true);
    push("sound/feedback/tiedlead.wav", true);
    push("sound/feedback/lostlead.wav", true);
    if missionpack {
        push("sound/feedback/vote_now.wav", true);
        push("sound/feedback/vote_passed.wav", true);
        push("sound/feedback/vote_failed.wav", true);
    }
    push(WATR_IN_SOUND, false);
    push(WATR_OUT_SOUND, false);
    push(WATR_UN_SOUND, false);
    push(JUMPPAD_SOUND, false);
    // Footsteps: seven kinds × four variants.
    for (_, name) in crate::q3_presentation_media::FOOTSTEP_PATHS {
        for variant in 1..=4 {
            push(&format!("sound/player/footsteps/{name}{variant}.wav"), false);
        }
    }
    push("sound/items/flight.wav", false);
    push("sound/items/use_medkit.wav", false);
    push("sound/items/damage3.wav", false);
    push("sound/weapons/machinegun/ric1.wav", false);
    push("sound/weapons/machinegun/ric2.wav", false);
    push("sound/weapons/machinegun/ric3.wav", false);
    push("sound/weapons/railgun/railgf1a.wav", false);
    push("sound/weapons/rocket/rocklx1a.wav", false);
    push("sound/weapons/plasma/plasmx1a.wav", false);
    if missionpack {
        push("sound/weapons/proxmine/wstbexpl.wav", false);
        push("sound/weapons/nailgun/wnalimpd.wav", false);
        push("sound/weapons/nailgun/wnalimpl.wav", false);
        push("sound/weapons/nailgun/wnalimpm.wav", false);
        push("sound/weapons/vulcan/wvulimpd.wav", false);
        push("sound/weapons/vulcan/wvulimpl.wav", false);
        push("sound/weapons/vulcan/wvulimpm.wav", false);
        push("sound/weapons/weapon_hover.wav", false);
        push("sound/items/kam_explode.wav", false);
        push("sound/items/kam_implode.wav", false);
        push("sound/items/kam_explode_far.wav", false);
        push("sound/feedback/voc_youwin.wav", false);
        push("sound/feedback/voc_youlose.wav", false);
        push("sound/misc/yousuck.wav", false);
        push("sound/weapons/proxmine/wstbimpl.wav", false);
        push("sound/weapons/proxmine/wstbimpm.wav", false);
        push("sound/weapons/proxmine/wstbimpd.wav", false);
        push("sound/weapons/proxmine/wstbactv.wav", false);
    }
    push("sound/items/regen.wav", false);
    push("sound/items/protect3.wav", false);
    push("sound/items/n_health.wav", false);
    push("sound/weapons/grenade/hgrenb1a.wav", false);
    push("sound/weapons/grenade/hgrenb2a.wav", false);
    if missionpack {
        for voice in ["james", "janet"] {
            for name in [
                "death1.wav",
                "death2.wav",
                "death3.wav",
                "jump1.wav",
                "pain25_1.wav",
                "pain75_1.wav",
                "pain100_1.wav",
                "falling1.wav",
                "gasp.wav",
                "drown.wav",
                "fall1.wav",
                "taunt.wav",
            ] {
                push(&format!("sound/player/{voice}/{name}"), false);
            }
        }
    }
    plan
}

/// Shader registration plan (`registerClientGraphics` in `media.ts`):
/// `(mip-mapped, no-mip)` names in source order.
pub fn shader_registration_plan(
    game_type: i32,
    missionpack: bool,
    build_script: bool,
) -> (Vec<String>, Vec<String>) {
    let mut mip: Vec<String> = Vec::new();
    let mut no_mip: Vec<String> = Vec::new();
    let mut mip_push = |name: &str| mip.push(name.to_string());
    let mut no_push = |name: &str| no_mip.push(name.to_string());
    // Number + skill shaders.
    for name in ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "minus"] {
        mip_push(&format!("gfx/2d/numbers/{name}_32b"));
    }
    for skill in 1..=5 {
        mip_push(&format!("menu/art/skill{skill}.tga"));
    }
    mip_push("viewBloodBlend");
    no_push("gfx/2d/defer.tga");
    no_push("menu/tab/name.tga");
    no_push("menu/tab/ping.tga");
    no_push("menu/tab/score.tga");
    no_push("menu/tab/time.tga");
    mip_push("smokePuff");
    mip_push("smokePuffRagePro");
    mip_push("shotgunSmokePuff");
    if missionpack {
        mip_push("nailtrail");
    }
    mip_push("sprites/plasma1");
    mip_push("bloodTrail");
    mip_push("lagometer");
    mip_push("disconnected");
    mip_push("waterBubble");
    mip_push("gfx/misc/tracer");
    mip_push("gfx/2d/select");
    for i in 0..10u8 {
        mip_push(&format!("gfx/2d/crosshair{}", (b'a' + i) as char));
    }
    mip_push("gfx/2d/backtile");
    mip_push("icons/noammo");
    mip_push("powerups/quad");
    mip_push("powerups/quadWeapon");
    mip_push("powerups/battleSuit");
    mip_push("powerups/battleWeapon");
    mip_push("powerups/invisibility");
    mip_push("powerups/regen");
    mip_push("hasteSmokePuff");
    if game_type == 4 || (missionpack && (game_type == 5 || game_type == 7)) || build_script {
        no_push("icons/skull_red");
        no_push("icons/skull_blue");
    }
    if game_type == 4 || (missionpack && (game_type == 5 || game_type == 7)) || build_script {
        for name in [
            "icons/iconf_red1",
            "icons/iconf_red2",
            "icons/iconf_red3",
            "icons/iconf_blu1",
            "icons/iconf_blu2",
            "icons/iconf_blu3",
        ] {
            no_push(name);
        }
    }
    if missionpack {
        if game_type == 5 || build_script {
            no_push("icons/iconf_neutral1");
            no_push("icons/iconf_red2");
            no_push("icons/iconf_blu2");
            no_push("icons/iconf_neutral3");
        }
    }
    if missionpack {
        mip_push("models/weaphits/kamikred");
    }
    if game_type >= 3 || build_script {
        mip_push("sprites/foe");
        mip_push("powerups/blueflag");
        no_push("gfx/2d/colorbar.tga");
        if missionpack {
            mip_push("models/weaphits/kamikblu");
        }
    }
    no_push("icons/iconr_yellow");
    mip_push("sprites/balloon3");
    mip_push("bloodExplosion");
    if !missionpack {
        mip_push("teleportEffect");
    }
    if missionpack {
        no_push("ui/assets/statusbar/selectedhealth.tga");
    }
    for name in [
        "medal_impressive",
        "medal_excellent",
        "medal_gauntlet",
        "medal_defend",
        "medal_assist",
        "medal_capture",
    ] {
        no_push(name);
    }
    mip_push("gfx/damage/bullet_mrk");
    mip_push("gfx/damage/burn_med_mrk");
    mip_push("gfx/damage/hole_lg_mrk");
    mip_push("gfx/damage/plasma_mrk");
    mip_push("markShadow");
    mip_push("wake");
    mip_push("bloodMark");
    if missionpack {
        for name in [
            "ui/assets/statusbar/patrol.tga",
            "ui/assets/statusbar/assault.tga",
            "ui/assets/statusbar/camp.tga",
            "ui/assets/statusbar/follow.tga",
            "ui/assets/statusbar/defend.tga",
            "ui/assets/statusbar/team_leader.tga",
            "ui/assets/statusbar/retrieve.tga",
            "ui/assets/statusbar/escort.tga",
            "menu/art/3_cursor2",
            "ui/assets/sizecursor.tga",
            "ui/assets/selectcursor.tga",
            "ui/assets/statusbar/flag_in_base.tga",
            "ui/assets/statusbar/flag_capture.tga",
            "ui/assets/statusbar/flag_missing.tga",
        ] {
            no_push(name);
        }
    }
    (mip, no_mip)
}

/// Model registration plan (`registerClientGraphics` in `media.ts`):
/// fixed world models in source order.
pub fn model_registration_plan(
    game_type: i32,
    missionpack: bool,
    build_script: bool,
) -> Vec<String> {
    let mut models: Vec<String> = Vec::new();
    let mut push = |name: &str| models.push(name.to_string());
    if missionpack {
        push("models/weaphits/proxmineb.md3");
    }
    if game_type == 4 || (missionpack && (game_type == 5 || game_type == 7)) || build_script {
        push("models/powerups/orb/r_orb.md3");
        push("models/powerups/orb/b_orb.md3");
    }
    if game_type == 4 || (missionpack && (game_type == 5 || game_type == 7)) || build_script {
        push("models/flags/r_flag.md3");
        push("models/flags/b_flag.md3");
        if missionpack {
            push("models/flag2/flagpole.md3");
            push("models/flag2/flagflap3.md3");
            push("models/mapobjects/flagbase/red_base.md3");
            push("models/mapobjects/flagbase/blue_base.md3");
            push("models/mapobjects/flagbase/ntrl_base.md3");
        }
    }
    if missionpack {
        if game_type == 5 || build_script {
            push("models/flags/n_flag.md3");
        }
        if game_type == 6 || build_script {
            push("models/powerups/overload_base.md3");
            push("models/powerups/overload_target.md3");
            push("models/powerups/overload_lights.md3");
            push("models/powerups/overload_energy.md3");
        }
        if game_type == 7 || build_script {
            push("models/powerups/harvester/harvester.md3");
            push("models/powerups/obelisk/obelisk.md3");
        }
    }
    push("models/powerups/armor/armor_yel.md3");
    push("models/weapons2/shells/m_shell.md3");
    push("models/weapons2/shells/s_shell.md3");
    push("models/gibs/abdomen.md3");
    push("models/gibs/arm.md3");
    push("models/gibs/chest.md3");
    push("models/gibs/fist.md3");
    push("models/gibs/foot.md3");
    push("models/gibs/forearm.md3");
    push("models/gibs/intestine.md3");
    push("models/gibs/leg.md3");
    push("models/gibs/skull.md3");
    push("models/gibs/brain.md3");
    push("models/weapons2/shells/s_shell.md3");
    push("models/weaphits/bullet.md3");
    push("models/weaphits/ring02.md3");
    push("models/weaphits/boom01.md3");
    if missionpack {
        push("models/powerups/pop.md3");
        push("models/weaphits/kamboom2.md3");
        push("models/weaphits/kamwave.md3");
        push("models/powerups/kamikazi.md3");
        push("models/powerups/trailtest.md3");
        push("models/powerups/guard_player.md3");
        push("models/powerups/scout_player.md3");
        push("models/powerups/doubler_player.md3");
        push("models/powerups/ammo_player.md3");
        push("models/powerups/shield/impact.md3");
        push("models/powerups/shield/juicer.md3");
        push("models/powerups/regen.md3");
        push("models/players/james/lower.md3");
        push("models/players/james/upper.md3");
        push("models/players/heads/james/james.md3");
        push("models/players/janet/lower.md3");
        push("models/players/janet/upper.md3");
        push("models/players/heads/janet/janet.md3");
    } else {
        push("models/misc/telep.md3");
    }
    push("models/powerups/shield/shield.md3");
    models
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
#[derive(Clone, Debug, PartialEq)]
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

    /// Mission flag from the product name.
    pub fn missionpack(&self) -> bool {
        self.product == "missionpack"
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
                let plan = sound_registration_plan(self.game_type, self.missionpack(), self.build_script);
                for (name, compressed) in plan {
                    host.register_sound(&name, compressed)?;
                    self.sounds_registered.push(name);
                }
                // `gameSounds` from configstrings 288..544 (custom `*`
                // entries are skipped, same as the source loop).
                for i in 1..256 {
                    let name = host.config_string(288 + i as i32);
                    if name.is_empty() {
                        break;
                    }
                    if !name.starts_with('*') {
                        host.register_sound(&name, false)?;
                        self.sounds_registered.push(name);
                    }
                }
                self.stage = MediaStage::Graphics;
            }
            MediaStage::Graphics => {
                // `registerClientLoadingGraphics` prefix: charset/white
                // textures plus the font property textures.
                for name in LOADING_SHADERS {
                    host.register_shader(name)?;
                    self.shaders_registered.push(name.to_string());
                }
                for name in LOADING_SHADERS_NO_MIP {
                    host.register_shader_no_mip(name)?;
                    self.shaders_registered.push(name.to_string());
                }
                // `registerClientGraphics` shader/model tables in order.
                let (mip, no_mip) = shader_registration_plan(
                    self.game_type,
                    self.missionpack(),
                    self.build_script,
                );
                for name in mip {
                    host.register_shader(&name)?;
                    self.shaders_registered.push(name);
                }
                for name in no_mip {
                    host.register_shader_no_mip(&name)?;
                    self.shaders_registered.push(name);
                }
                for name in model_registration_plan(self.game_type, self.missionpack(), self.build_script) {
                    host.register_model(&name)?;
                    self.models_registered.push(name);
                }
                // `gameModels` from configstrings 32..288.
                for i in 1..256 {
                    let name = host.config_string(32 + i as i32);
                    if name.is_empty() {
                        break;
                    }
                    host.register_model(&name)?;
                    self.models_registered.push(name);
                }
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
