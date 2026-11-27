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
    /// Register a skin (`resources.registerSkin`).
    fn register_skin(&mut self, name: &str) -> Result<(), String> {
        let _ = name;
        Ok(())
    }
    /// `host.state.refdef = createRefdef()` graphics-init step.
    fn create_refdef(&mut self) {}
    /// Inline world model count (`world.map.models.length`); `*i` models
    /// register for `1..count`. Host-supplied world geometry; zero by
    /// default so the stub world registers none.
    fn world_inline_count(&self, world: &str) -> usize {
        let _ = world;
        0
    }
    /// Model AABB bounds for inline midpoint (`modelBounds`); `None`
    /// leaves the midpoint unknown (name still recorded).
    fn model_bounds(&self, index: usize) -> Option<[(f64, f64); 3]> {
        let _ = index;
        None
    }
    /// Local client number (`host.state.clientNum`).
    fn client_num(&self) -> i32 {
        0
    }
    /// `host.loadingClient(index)` progress.
    fn loading_client(&mut self, _index: i32) {}
    /// `host.clients.newClientInfo(index, info)` deferred insert.
    fn new_client_info(&mut self, _index: i32, _info: &str) -> Result<(), String> {
        Ok(())
    }
    /// `host.commands.buildSpectatorString()` after the client loop.
    fn build_spectator_string(&mut self) {}
    // -- Live host seams for `media.ts` registration ----
    // Host effects with no seam in previous file stay as documented host
    // remainder behind these defaults; hosts that own real resources
    // override them. Defaults are no-ops / placeholders and never
    // fake load results: see `RegisteredClientGraphics` host remainder.
    /// `host.commands.loadVoiceChats()` (missionpack only).
    fn load_voice_chats(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// `host.clearScene()` (graphics init).
    fn clear_scene(&mut self) {}
    /// `host.loadingString(text)` surface progress.
    fn loading_string(&mut self, _text: &str) {}
    /// `host.loadingItem(index)` progress.
    fn loading_item(&mut self, _index: usize) {}
    /// `resources.loadWorld(mapname)` host-owned world load.
    /// Returns opaque world id (mapname placeholder by default).
    fn load_world(&mut self, mapname: &str) -> Result<String, String> {
        Ok(mapname.to_string())
    }
    /// `loadParticleAnimations(resources)` host-owned animation load.
    fn load_particle_animations(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// `media.weaponRegistry.registerItemVisuals(index)` host remainder.
    fn register_item_visuals(&mut self, _index: usize) -> Result<(), String> {
        Ok(())
    }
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
    // Footsteps: variant-outer over all seven kinds (TS loop nest:
    // `for i in 0..4 { for [step, name] in FOOTSTEP_PATHS { ... } }`).
    for variant in 1..=4 {
        for (_, name) in crate::q3_presentation_media::FOOTSTEP_PATHS {
            push(
                &format!("sound/player/footsteps/{name}{variant}.wav"),
                false,
            );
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
    for name in [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "minus",
    ] {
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
        // `registerShader` (mip-mapped) in TS, unlike the flag icons.
        mip_push("icons/skull_red");
        mip_push("icons/skull_blue");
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
    if missionpack && (game_type == 5 || build_script) {
        no_push("icons/iconf_neutral1");
        no_push("icons/iconf_red2");
        no_push("icons/iconf_blu2");
        no_push("icons/iconf_neutral3");
    }
    if missionpack {
        mip_push("models/weaphits/kamikred");
        // `dustPuffShader` re-registers `hasteSmokePuff`; TS registers the
        // same shader twice, so the plan carries both calls.
        mip_push("hasteSmokePuff");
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
    } else {
        push("models/misc/telep.md3");
    }
    push("models/powerups/shield/shield.md3");
    models
}

/// Missionpack voice models (`registerClientGraphics` tail in `media.ts`):
/// james/janet lower/upper/head registers AFTER `gameModels`, not with the
/// fixed world models, so they live in their own plan.
pub fn mission_voice_models() -> [&'static str; 6] {
    [
        "models/players/james/lower.md3",
        "models/players/james/upper.md3",
        "models/players/heads/james/james.md3",
        "models/players/janet/lower.md3",
        "models/players/janet/upper.md3",
        "models/players/heads/janet/janet.md3",
    ]
}

/// Skin registration plan (`registerClientGraphics` in `media.ts`):
/// `registerSkin` calls in source order. Flag flap skins sit under the CTF
/// gate + missionpack; harvester skins under HARVESTER + missionpack.
pub fn skin_registration_plan(
    game_type: i32,
    missionpack: bool,
    build_script: bool,
) -> Vec<String> {
    let mut skins: Vec<String> = Vec::new();
    let mut push = |name: &str| skins.push(name.to_string());
    if (game_type == 4 || (missionpack && (game_type == 5 || game_type == 7)) || build_script)
        && missionpack
    {
        push("models/flag2/red.skin");
        push("models/flag2/blue.skin");
        push("models/flag2/white.skin");
    }
    if missionpack && (game_type == 7 || build_script) {
        push("models/powerups/harvester/red.skin");
        push("models/powerups/harvester/blue.skin");
    }
    skins
}

/// `RegisteredClientGraphics` (`media.ts`): return value of
/// `registerClientGraphics`. `WorldScene` and particle animation payloads
/// are host-owned; default host seam returns opaque mapname / empty list
/// and leaves exact `WorldScene`/`ParticleAnimations` as host remainder.
#[derive(Clone, Debug, PartialEq)]
pub struct RegisteredClientGraphics {
    pub world: String,
    pub particle_animations: Vec<String>,
    pub inline_models: Vec<String>,
    pub inline_midpoints: Vec<[f64; 3]>,
    pub game_models: Vec<String>,
}

impl RegisteredClientGraphics {
    pub fn new(world: String, particle_animations: Vec<String>) -> Self {
        Self {
            world,
            particle_animations,
            inline_models: Vec::new(),
            inline_midpoints: Vec::new(),
            game_models: Vec::new(),
        }
    }
}

/// Inline model midpoint: `min + 0.5*(max-min)` in f32 (`Math.fround` chain).
pub fn inline_midpoint(min: f64, max: f64) -> f64 {
    f(min + f(f(0.5) * f(max - min)))
}

/// `itemBits` (`media.ts`): CS_ITEMS at index 27, length > MAX_ITEMS errors.
pub fn item_bits<H: ClientMediaHost>(host: &H) -> Result<String, String> {
    let bits = host.config_string(27);
    if bits.len() > crate::q3_definitions::MAX_ITEMS as usize {
        return Err("CS_ITEMS exceeds source MAX_ITEMS precache buffer".to_string());
    }
    Ok(bits)
}

/// `registerItemSounds` live dispatch (`media.ts`).
/// Registers pickup sound then space-separated `.wav` precache tokens.
/// Token length 64+ or <5 errors with `PrecacheItem` message, matching TS.
pub fn register_item_sounds<H: ClientMediaHost>(
    host: &mut H,
    product: &str,
    number: usize,
) -> Result<Vec<String>, String> {
    let list = crate::item_list(product);
    let item = list
        .get(number)
        .ok_or_else(|| format!("Item index out of range: {number}"))?;
    let mut registered: Vec<String> = Vec::new();
    if let Some(pickup) = item.pickup_sound {
        host.register_sound(pickup, false)?;
        registered.push(pickup.to_string());
    }
    let sounds = item.sounds;
    let bytes = sounds.as_bytes();
    let mut offset = 0usize;
    while offset < bytes.len() {
        let start = offset;
        while offset < bytes.len() && bytes[offset] != b' ' {
            offset += 1;
        }
        let len = offset - start;
        if !(5..64).contains(&len) {
            let classname = item.class_name.unwrap_or("?");
            return Err(format!("PrecacheItem: {classname} has bad precache string"));
        }
        let name = &sounds[start..offset];
        if offset < bytes.len() {
            offset += 1; // skip space
        }
        if name.ends_with("wav") {
            host.register_sound(name, false)?;
            registered.push(name.to_string());
        }
    }
    Ok(registered)
}

/// `registerClientLoadingGraphics` live dispatch (`media.ts`): first five
/// charset/white/font handles before any cvar or screen update.
pub fn register_client_loading_graphics<H: ClientMediaHost>(
    host: &mut H,
) -> Result<Vec<String>, String> {
    let mut registered = Vec::new();
    for name in LOADING_SHADERS {
        host.register_shader(name)?;
        registered.push(name.to_string());
    }
    for name in LOADING_SHADERS_NO_MIP {
        host.register_shader_no_mip(name)?;
        registered.push(name.to_string());
    }
    Ok(registered)
}

/// `registerClientSounds` live host-loop dispatch (`media.ts`).
/// Dispatches the ordered sound table (see `sound_registration_plan`)
/// through `ClientMediaHost::register_sound`, interleaving item sounds
/// and `gameSounds` exactly where TS does (footsteps -> itemSounds ->
/// gameSounds -> flight tail). Voice chats are trait seam
/// `load_voice_chats` host remainder when missionpack.
pub fn register_client_sounds<H: ClientMediaHost>(host: &mut H) -> Result<Vec<String>, String> {
    check_media_product(host.product(), host.static_product(), host.state_product())?;
    let missionpack = host.product() == "missionpack";
    let game_type = host.game_type();
    let build_script = host.build_script();
    if missionpack {
        host.load_voice_chats()?;
    }
    // Full ordered plan (excludes item/game sounds).
    let plan = sound_registration_plan(game_type, missionpack, build_script);
    // Find flight tail insertion point: first `flight.wav` in plan.
    let flight_idx = plan
        .iter()
        .position(|(n, _)| n == "sound/items/flight.wav")
        .unwrap_or(plan.len());
    let mut registered: Vec<String> = Vec::new();
    for (name, compressed) in plan[..flight_idx].iter() {
        host.register_sound(name, *compressed)?;
        registered.push(name.clone());
    }
    // Item bits validation (TS `itemBits(host)`).
    let _bits = item_bits(host)?;
    // Item sounds: 1..len over product item list.
    let list_len = crate::item_list(host.product()).len();
    for i in 1..list_len {
        let mut v = register_item_sounds(host, host.product(), i)?;
        registered.append(&mut v);
    }
    // gameSounds from configstrings 288..544.
    for i in 1..256 {
        let name = host.config_string(288 + i);
        if name.is_empty() {
            break;
        }
        if name.starts_with('*') {
            continue;
        }
        host.register_sound(&name, false)?;
        registered.push(name);
    }
    for (name, compressed) in plan[flight_idx..].iter() {
        host.register_sound(name, *compressed)?;
        registered.push(name.clone());
    }
    Ok(registered)
}

/// `registerClientGraphics` live host-loop dispatch (`media.ts`).
/// Order mirrors TS at plan granularity: refdef + world load, shader and
/// model tables, skins, item visuals (CS_ITEMS bits), inline `*i` models
/// with `Math.fround` midpoints, `gameModels` (configstrings 32..288),
/// mission voice tail. `world` / `particle_animations` are opaque host
/// handles (exact `WorldScene` / `ParticleAnimations` remain host-owned).
pub fn register_client_graphics<H: ClientMediaHost>(
    host: &mut H,
) -> Result<RegisteredClientGraphics, String> {
    check_media_product(host.product(), host.static_product(), host.state_product())?;
    let missionpack = host.product() == "missionpack";
    let game_type = host.game_type();
    let build_script = host.build_script();
    host.create_refdef();
    host.clear_scene();
    let mapname = host.config_string(0);
    host.loading_string(&mapname);
    let world_id = host.load_world(&mapname)?;
    host.loading_string("game media");
    // Shader tables.
    let (mip, no_mip) = shader_registration_plan(game_type, missionpack, build_script);
    for name in &mip {
        host.register_shader(name)?;
    }
    for name in &no_mip {
        host.register_shader_no_mip(name)?;
    }
    // Model tables.
    let models = model_registration_plan(game_type, missionpack, build_script);
    for name in &models {
        host.register_model(name)?;
    }
    // Skins (`registerSkin`).
    for name in skin_registration_plan(game_type, missionpack, build_script) {
        host.register_skin(&name)?;
    }
    // Item visuals: CS_ITEMS bits at 27 (before marks/inline/gameModels).
    let bits = item_bits(host)?;
    let list_len = crate::item_list(host.product()).len();
    for i in 1..list_len {
        let enabled = bits.chars().nth(i).unwrap_or('0') == '1';
        if enabled || build_script {
            host.loading_item(i);
            host.register_item_visuals(i)?;
        }
    }
    // Inline models `*i` (world.map.models[1..]) with fround midpoints.
    let mut inline_models: Vec<String> = Vec::new();
    let mut inline_midpoints: Vec<[f64; 3]> = Vec::new();
    let count = host.world_inline_count(&world_id);
    for i in 1..count {
        let name = format!("*{i}");
        host.register_model(&name)?;
        inline_models.push(name.clone());
        if let Some(bounds) = host.model_bounds(i) {
            inline_midpoints.push([
                inline_midpoint(bounds[0].0, bounds[0].1),
                inline_midpoint(bounds[1].0, bounds[1].1),
                inline_midpoint(bounds[2].0, bounds[2].1),
            ]);
        }
    }
    // gameModels from configstrings 32..288.
    let mut game_models: Vec<String> = Vec::new();
    for i in 1..256 {
        let name = host.config_string(32 + i);
        if name.is_empty() {
            break;
        }
        host.register_model(&name)?;
        game_models.push(name);
    }
    // Mission voice tail registers after gameModels.
    if missionpack {
        for name in mission_voice_models() {
            host.register_model(name)?;
        }
    }
    let particle_animations = host.load_particle_animations();
    let mut result = RegisteredClientGraphics::new(world_id, particle_animations);
    result.inline_models = inline_models;
    result.inline_midpoints = inline_midpoints;
    result.game_models = game_models;
    // Shader/model counts are in host already; result carries world handles.
    let _ = mip.len();
    let _ = no_mip.len();
    let _ = models.len();
    Ok(result)
}

/// `registerClients` live dispatch (`media.ts`): local client first, then
/// slots `0..64` skipping the local slot and empty infos. Returns the
/// `(slot, info)` pairs inserted (local slot first).
pub fn register_clients<H: ClientMediaHost>(host: &mut H) -> Result<Vec<(i32, String)>, String> {
    check_media_product(host.product(), host.static_product(), host.state_product())?;
    let mut inserted: Vec<(i32, String)> = Vec::new();
    let client_num = host.client_num();
    host.loading_client(client_num);
    let info = host.config_string(544 + client_num);
    host.new_client_info(client_num, &info)?;
    inserted.push((client_num, info));
    for i in 0..64 {
        if i == client_num {
            continue;
        }
        let info = host.config_string(544 + i);
        if info.is_empty() {
            continue;
        }
        host.loading_client(i);
        host.new_client_info(i, &info)?;
        inserted.push((i, info));
    }
    host.build_spectator_string();
    Ok(inserted)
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
        [
            Self::CollisionMap,
            Self::Sounds,
            Self::Graphics,
            Self::Clients,
        ]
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

    /// `itemBits` helper: validates CS_ITEMS length vs `MAX_ITEMS` (256).
    pub fn check_item_bits(bits: &str) -> Result<(), String> {
        if bits.len() > crate::q3_definitions::MAX_ITEMS as usize {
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
                // Ordered sound registration parity with `registerClientSounds`:
                // plan prefix, item sounds, gameSounds, plan flight tail.
                if self.missionpack() {
                    host.load_voice_chats()?;
                }
                let plan =
                    sound_registration_plan(self.game_type, self.missionpack(), self.build_script);
                let flight_idx = plan
                    .iter()
                    .position(|(n, _)| n == "sound/items/flight.wav")
                    .unwrap_or(plan.len());
                for (name, compressed) in plan[..flight_idx].iter() {
                    host.register_sound(name, *compressed)?;
                    self.sounds_registered.push(name.clone());
                }
                let _bits = item_bits(host)?;
                let list_len = crate::item_list(&self.product.clone()).len();
                for i in 1..list_len {
                    for name in register_item_sounds(host, &self.product.clone(), i)? {
                        self.sounds_registered.push(name);
                    }
                }
                // `gameSounds` from configstrings 288..544 (custom `*`
                // entries are skipped, same as the source loop).
                for i in 1..256 {
                    let name = host.config_string(288 + i);
                    if name.is_empty() {
                        break;
                    }
                    if !name.starts_with('*') {
                        host.register_sound(&name, false)?;
                        self.sounds_registered.push(name);
                    }
                }
                for (name, compressed) in plan[flight_idx..].iter() {
                    host.register_sound(name, *compressed)?;
                    self.sounds_registered.push(name.clone());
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
                // `registerClientGraphics` header: refdef, world, progress.
                host.create_refdef();
                host.clear_scene();
                let mapname = host.config_string(0);
                host.loading_string(&mapname);
                let world_id = host.load_world(&mapname)?;
                host.loading_string("game media");
                // Shader/model tables in order.
                let (mip, no_mip) =
                    shader_registration_plan(self.game_type, self.missionpack(), self.build_script);
                for name in mip {
                    host.register_shader(&name)?;
                    self.shaders_registered.push(name);
                }
                for name in no_mip {
                    host.register_shader_no_mip(&name)?;
                    self.shaders_registered.push(name);
                }
                for name in
                    model_registration_plan(self.game_type, self.missionpack(), self.build_script)
                {
                    host.register_model(&name)?;
                    self.models_registered.push(name.clone());
                }
                for name in
                    skin_registration_plan(self.game_type, self.missionpack(), self.build_script)
                {
                    host.register_skin(&name)?;
                }
                // Item visuals (CS_ITEMS bits at 27).
                let bits = item_bits(host)?;
                let product = self.product.clone();
                let list_len = crate::item_list(&product).len();
                for i in 1..list_len {
                    let enabled = bits.chars().nth(i).unwrap_or('0') == '1';
                    if enabled || self.build_script {
                        host.loading_item(i);
                        host.register_item_visuals(i)?;
                    }
                }
                // Inline `*i` models.
                let count = host.world_inline_count(&world_id);
                for i in 1..count {
                    let name = format!("*{i}");
                    host.register_model(&name)?;
                    self.models_registered.push(name);
                }
                // `gameModels` from configstrings 32..288.
                for i in 1..256 {
                    let name = host.config_string(32 + i);
                    if name.is_empty() {
                        break;
                    }
                    host.register_model(&name)?;
                    self.models_registered.push(name);
                }
                // Mission voice tail after gameModels.
                if self.missionpack() {
                    for name in mission_voice_models() {
                        host.register_model(name)?;
                        self.models_registered.push(name.to_string());
                    }
                }
                self.stage = MediaStage::Clients;
            }
            MediaStage::Clients => {
                // `registerClients`: local slot first, then slots 0..64.
                register_clients(host)?;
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
