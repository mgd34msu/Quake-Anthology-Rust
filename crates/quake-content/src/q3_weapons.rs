// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 weapon presentation kernels. Pure core of
//! `src/content/q3/presentation/weapons.ts` (cg_weapons.c): impact sounds,
//! surface masks, and weapon selection cycling.

use crate::q3_arsenal::{
    WP_BFG, WP_CHAINGUN, WP_GRAPPLING_HOOK, WP_GRENADE_LAUNCHER, WP_LIGHTNING, WP_MACHINEGUN,
    WP_NAILGUN, WP_PLASMAGUN, WP_PROX_LAUNCHER, WP_RAILGUN, WP_ROCKET_LAUNCHER, WP_SHOTGUN,
};
use crate::q3_presentation_audio::sound_handle;
use crate::q3_ref_entity::{SceneModel, SceneShader};

pub const IMPACT_DEFAULT: i32 = 0;
pub const IMPACT_METAL: i32 = 1;
pub const IMPACT_FLESH: i32 = 2;
pub const CONTENTS_WATER: i32 = 32;
pub const MASK_SHOT: i32 = 1 | 0x200_0000 | 0x400_0000;
pub const SURF_NOIMPACT: i32 = 16;
pub const SURF_METALSTEPS: i32 = 4096;
pub const WEAPON_SLOTS: i32 = 16;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Impact sound for a wall hit: metal steps get METAL.
pub fn impact_sound(surface_flags: i32) -> i32 {
    if (surface_flags & SURF_METALSTEPS) != 0 {
        IMPACT_METAL
    } else {
        IMPACT_DEFAULT
    }
}

/// Whether a trace hit rejects impacts.
pub fn no_impact(surface_flags: i32) -> bool {
    (surface_flags & SURF_NOIMPACT) != 0
}

/// Weapon cycling step with wrap over 16 slots.
pub fn cycle_step(selected: i32, direction: i32) -> i32 {
    (selected + direction + WEAPON_SLOTS) % WEAPON_SLOTS
}

/// Out-of-ammo fallback scan: first selectable below the current index.
pub fn out_of_ammo_scan(selectable: &[bool; 16], from: i32) -> i32 {
    let mut index = from.min(15);
    while index > 0 {
        if selectable[index as usize] {
            return index;
        }
        index -= 1;
    }
    -1
}

/// Selectable weapon numbers: 1..=15 with ammo and ownership.
pub fn is_selectable(number: i32, ammo: i32, owned_bit: bool) -> bool {
    (1..=15).contains(&number) && ammo != 0 && owned_bit
}

// --- Live layer: ClientWeaponSelection / ClientWeaponRuntime / MediaRegistry / emit* ---
// Port of `ClientWeaponSelection`, `ClientWeaponRuntime` and
// `ClientWeaponMediaRegistry` in `src/content/q3/presentation/weapons.ts`
// over the pure kernels above. Renderer/effect output stays host-bound.

/// `RegisteredWeaponEffects` in `weapons.ts`: the shader/model/sound
/// handles `registerWeaponSpecific` fills per weapon. `None`/`0` is a
/// TS `null` handle; the model default is `SceneModel::Default`
/// (TS `DEFAULT_MODEL`).
#[derive(Clone, Debug, PartialEq)]
pub struct RegisteredWeaponEffects {
    pub lightning_shader: Option<SceneShader>,
    pub lightning_explosion_model: SceneModel,
    pub lightning_hit_sounds: [i32; 3],
    pub bullet_explosion_shader: Option<SceneShader>,
    pub rocket_explosion_shader: Option<SceneShader>,
    pub grenade_explosion_shader: Option<SceneShader>,
    pub plasma_explosion_shader: Option<SceneShader>,
    pub rail_explosion_shader: Option<SceneShader>,
    pub bfg_explosion_shader: Option<SceneShader>,
    pub rail_rings_shader: Option<SceneShader>,
    pub rail_core_shader: Option<SceneShader>,
}

impl RegisteredWeaponEffects {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Default for RegisteredWeaponEffects {
    fn default() -> Self {
        Self {
            lightning_shader: None,
            lightning_explosion_model: SceneModel::Default,
            lightning_hit_sounds: [0, 0, 0],
            bullet_explosion_shader: None,
            rocket_explosion_shader: None,
            grenade_explosion_shader: None,
            plasma_explosion_shader: None,
            rail_explosion_shader: None,
            bfg_explosion_shader: None,
            rail_rings_shader: None,
            rail_core_shader: None,
        }
    }
}

/// `WeaponRegistrationAudio` plus the resources pair
/// (`registerModel` / `registerShader`) in `weapons.ts`: the async
/// asset boundary registration runs synchronously from previously
/// prepared bytes. Sound registration returns the bank index
/// (`SoundBankHost::load` shape); `sound_handle` maps it to the
/// stored handle below (0 for a TS `null` sound).
pub trait WeaponRegistrationHost {
    fn register_shader(&mut self, name: &str) -> SceneShader;
    fn register_model(&mut self, name: &str) -> SceneModel;
    fn register_sound(&mut self, path: &str) -> Option<usize>;
}

/// `registerWeaponSpecific` effects half (`weapons.ts`): fills
/// `effects` from the host seam in switch order. Arms with no
/// effects write (gauntlet, shotgun, nailgun, default) leave
/// `effects` untouched, matching the TS default arm.
pub fn register_weapon_effects<H: WeaponRegistrationHost>(
    effects: &mut RegisteredWeaponEffects,
    weapon: i32,
    host: &mut H,
) {
    match weapon {
        WP_LIGHTNING => {
            effects.lightning_shader = Some(host.register_shader("lightningBoltNew"));
            effects.lightning_explosion_model = host.register_model("models/weaphits/crackle.md3");
            effects.lightning_hit_sounds = [
                sound_handle(host.register_sound("sound/weapons/lightning/lg_hit.wav")),
                sound_handle(host.register_sound("sound/weapons/lightning/lg_hit2.wav")),
                sound_handle(host.register_sound("sound/weapons/lightning/lg_hit3.wav")),
            ];
        }
        WP_GRAPPLING_HOOK => {
            effects.lightning_shader = Some(host.register_shader("lightningBoltNew"));
        }
        WP_CHAINGUN | WP_MACHINEGUN => {
            effects.bullet_explosion_shader = Some(host.register_shader("bulletExplosion"));
        }
        WP_ROCKET_LAUNCHER => {
            effects.rocket_explosion_shader = Some(host.register_shader("rocketExplosion"));
        }
        WP_PROX_LAUNCHER | WP_GRENADE_LAUNCHER => {
            effects.grenade_explosion_shader = Some(host.register_shader("grenadeExplosion"));
        }
        WP_PLASMAGUN => {
            effects.plasma_explosion_shader = Some(host.register_shader("plasmaExplosion"));
            effects.rail_rings_shader = Some(host.register_shader("railDisc"));
        }
        WP_RAILGUN => {
            effects.rail_explosion_shader = Some(host.register_shader("railExplosion"));
            effects.rail_rings_shader = Some(host.register_shader("railDisc"));
            effects.rail_core_shader = Some(host.register_shader("railCore"));
        }
        WP_BFG => {
            effects.bfg_explosion_shader = Some(host.register_shader("bfgExplosion"));
        }
        _ => {}
    }
}

/// `ClientWeaponMediaRegistry`: product-checked weapon media table.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientWeaponMediaRegistry {
    pub product: String,
    pub weapon_count: i32,
    pub flash_groups: [usize; 16],
    pub eject_kinds: [u8; 16],
    /// `effects` in `weapons.ts`: the registered weapon effects.
    pub effects: RegisteredWeaponEffects,
}

impl ClientWeaponMediaRegistry {
    pub fn new(product: &str, state_product: &str) -> Result<Self, String> {
        if product != state_product {
            return Err("Weapon media product differs from cgame state".to_string());
        }
        let weapon_count = if product == "baseq3" { 11 } else { 14 };
        let mut flash_groups = [1usize; 16];
        let mut eject_kinds = [0u8; 16];
        // kinds: 1 machinegun/chaingun brass, 2 shotgun brass, 3 nailgun smoke
        eject_kinds[WP_MACHINEGUN as usize] = 1;
        eject_kinds[WP_SHOTGUN as usize] = 2;
        eject_kinds[WP_NAILGUN as usize] = 3;
        eject_kinds[WP_CHAINGUN as usize] = 1;
        flash_groups[0] = 0;
        Ok(Self {
            product: product.to_string(),
            weapon_count,
            flash_groups,
            eject_kinds,
            effects: RegisteredWeaponEffects::default(),
        })
    }

    pub fn weapon_count_for(&self) -> i32 {
        self.weapon_count
    }

    pub fn eject_kind(&self, weapon: i32) -> u8 {
        if !(0..16).contains(&weapon) {
            0
        } else {
            self.eject_kinds[weapon as usize]
        }
    }

    pub fn check_weapon(&self, weapon: i32) -> Result<(), String> {
        if weapon < self.weapon_count {
            Ok(())
        } else {
            Err("CG_FireWeapon: ent->weapon >= WP_NUM_WEAPONS".to_string())
        }
    }
}

/// `ClientWeaponSelection` state (`weapons.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientWeaponSelection {
    pub time: i32,
    pub weapon_select: i32,
    pub weapon_select_time: i32,
    pub follow: bool,
}

impl ClientWeaponSelection {
    pub fn new(weapon_select: i32) -> Self {
        Self {
            time: 0,
            weapon_select,
            weapon_select_time: 0,
            follow: false,
        }
    }

    pub fn selectable(&self, number: i32, ammo: i32, owned_bit: bool) -> bool {
        is_selectable(number, ammo, owned_bit)
    }

    /// `cycleWeapon` over 16 slots, skipping gauntlet and unselectable.
    pub fn cycle(&mut self, direction: i32, ammo: &[i32; 16], owned: i32) -> Option<i32> {
        if self.follow {
            return None;
        }
        self.weapon_select_time = self.time;
        let original = self.weapon_select;
        for _ in 0..16 {
            self.weapon_select = cycle_step(self.weapon_select, direction);
            let owned_bit = (owned & (1 << self.weapon_select)) != 0;
            if self.weapon_select != WP_GRAPPLING_HOOK
                && is_selectable(
                    self.weapon_select,
                    ammo[self.weapon_select as usize],
                    owned_bit,
                )
            {
                return Some(self.weapon_select);
            }
        }
        self.weapon_select = original;
        None
    }

    pub fn select(&mut self, number: i32, owned: i32) -> bool {
        if self.follow || !(1..=15).contains(&number) {
            return false;
        }
        self.weapon_select_time = self.time;
        if (owned & (1 << number)) != 0 {
            self.weapon_select = number;
            true
        } else {
            false
        }
    }

    pub fn out_of_ammo(&mut self, ammo: &[i32; 16], owned: i32) {
        self.weapon_select_time = self.time;
        let mut selectable = [false; 16];
        for i in 0..16 {
            selectable[i] = is_selectable(i as i32, ammo[i], (owned & (1 << i)) != 0);
        }
        let found = out_of_ammo_scan(&selectable, 15);
        if found >= 0 {
            self.weapon_select = found;
        }
    }
}

/// `ShotgunPresentationHost` in `weapons.ts`.
pub trait ShotgunPresentationHost {
    fn smoke_enabled(&self) -> bool;
    fn trace(&self, start: [f64; 3], end: [f64; 3]) -> ([f64; 3], [f64; 3], i32, Option<i32>);
    fn water(&self, start: [f64; 3], end: [f64; 3]) -> [f64; 3];
    fn contents(&self, point: [f64; 3]) -> i32;
    fn is_player(&self, target: i32) -> bool;
    fn blood(&mut self, point: [f64; 3], normal: [f64; 3], target: i32);
    fn wall(&mut self, point: [f64; 3], normal: [f64; 3], sound: i32);
    fn bubbles(&mut self, start: [f64; 3], end: [f64; 3]);
    fn smoke(&mut self, origin: [f64; 3]);
}

/// One pellet endpoint bundle (`q3ShotgunEndpoints` precomputed host-side).
pub struct ShotgunShot {
    pub muzzle: [f64; 3],
    pub direction: [f64; 3],
    pub seed: i32,
}

/// `emitShotgunPresentation` in `weapons.ts`: per-pellet trace/contents
/// cascade reusing `impact_sound` / `no_impact` kernels. Endpoint expansion
/// is the host remainder (ballistics-math `q3ShotgunEndpoints`).
pub fn emit_shotgun_presentation<H: ShotgunPresentationHost>(
    host: &mut H,
    shot: &ShotgunShot,
    endpoints: &[[f64; 3]],
) {
    if host.smoke_enabled() {
        let length = (shot.direction[0] * shot.direction[0]
            + shot.direction[1] * shot.direction[1]
            + shot.direction[2] * shot.direction[2])
            .sqrt();
        let dir = if length == 0.0 {
            [0.0, 0.0, 0.0]
        } else {
            [
                shot.direction[0] / length,
                shot.direction[1] / length,
                shot.direction[2] / length,
            ]
        };
        if host.contents(shot.muzzle) & CONTENTS_WATER == 0 {
            host.smoke([
                shot.muzzle[0] + dir[0] * 32.0,
                shot.muzzle[1] + dir[1] * 32.0,
                shot.muzzle[2] + dir[2] * 32.0,
            ]);
        }
    }
    for end in endpoints {
        let (trace_end, normal, surface_flags, target) = host.trace(shot.muzzle, *end);
        let source = host.contents(shot.muzzle);
        let dest = host.contents(trace_end);
        if source == dest {
            if source & CONTENTS_WATER != 0 {
                host.bubbles(shot.muzzle, trace_end);
            }
        } else if source & CONTENTS_WATER != 0 {
            host.bubbles(shot.muzzle, host.water(*end, shot.muzzle));
        } else if dest & CONTENTS_WATER != 0 {
            host.bubbles(trace_end, host.water(shot.muzzle, *end));
        }
        if no_impact(surface_flags) {
            continue;
        }
        if let Some(target_num) = target {
            if host.is_player(target_num) {
                host.blood(trace_end, normal, target_num);
                continue;
            }
        }
        host.wall(trace_end, normal, impact_sound(surface_flags));
    }
}

/// `CG_FireWeapon` decision gate over the registry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FireDecision {
    None,
    QuadSound,
    FlashSound(usize),
    QuadAndFlashSound(usize),
    LightningGate,
}

pub fn fire_weapon_decision(
    weapon: i32,
    registry: &ClientWeaponMediaRegistry,
    powerups: i32,
    lightning_firing: i32,
    flash_available: usize,
) -> Result<FireDecision, String> {
    if weapon == 0 {
        return Ok(FireDecision::None);
    }
    registry.check_weapon(weapon)?;
    if weapon == WP_LIGHTNING && lightning_firing != 0 {
        return Ok(FireDecision::LightningGate);
    }
    if powerups & (1 << 1) != 0 {
        if flash_available > 0 {
            return Ok(FireDecision::QuadAndFlashSound(flash_available));
        }
        return Ok(FireDecision::QuadSound);
    }
    Ok(FireDecision::FlashSound(flash_available))
}

/// `missileTrail` gating: grapple/plasma/no-trail branches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MissileTrailDecision {
    Grapple,
    Plasma,
    Smoke,
    NoTrail,
}

/// Missile trail kind from weapon id.
pub fn missile_trail_decision(weapon: i32, no_projectile_trail: bool) -> MissileTrailDecision {
    if weapon == 10 {
        return MissileTrailDecision::Grapple;
    }
    if weapon == 8 {
        return MissileTrailDecision::Plasma;
    }
    if no_projectile_trail {
        return MissileTrailDecision::NoTrail;
    }
    MissileTrailDecision::Smoke
}

/// `bullet`/`tracer` gating kernels from `weapons.ts`.
pub fn bullet_tracer_wanted(source: i32, tracer_chance: f64) -> bool {
    source >= 0 && tracer_chance > 0.0
}

pub fn tracer_visible(length: f64) -> bool {
    length >= 100.0
}

/// `emitRailTrail` length gate (`weapons.ts` `CG_RailTrail`).
pub fn rail_trail_length(start: [f64; 3], end: [f64; 3]) -> f64 {
    let dx = end[0] - start[0];
    let dy = end[1] - start[1];
    let dz = end[2] - start[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// `emitPlasmaTrail` gate: needs a non-zero weapon id.
pub fn plasma_trail_wanted(weapon: i32) -> bool {
    weapon != 0
}

// --- ClientWeaponRuntime frame orchestration ---
// Port of the `ClientWeaponRuntime` fire/impact/view weapon bodies in
// `src/content/q3/presentation/weapons.ts` (`fireWeapon`, `missileTrail`,
// `missileHitWall`, `addViewWeapon`, `drawWeaponSelect`) over the
// kernels above. Renderer/effect output stays host-bound; the
// per-frame decision bundle below is real.

/// One-frame weapon fire outcome (`fireWeapon` decision bundle).
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponFireFrame {
    pub decision: FireDecision,
    pub trail: MissileTrailDecision,
    pub has_eject: bool,
    pub quad_sound: bool,
    pub muzzle_time: i32,
}

/// `fireWeapon` bundle: none/lightning/quad/flash plus trail kind,
/// eject kind and whether the muzzle timestamp advances.
pub fn fire_weapon_frame(
    weapon: i32,
    registry: &ClientWeaponMediaRegistry,
    powerups: i32,
    lightning_firing: i32,
    flash_available: usize,
    no_projectile_trail: bool,
    time: i32,
) -> Result<WeaponFireFrame, String> {
    let decision = fire_weapon_decision(
        weapon,
        registry,
        powerups,
        lightning_firing,
        flash_available,
    )?;
    let muzzle_time = if weapon == 0 { 0 } else { time };
    Ok(WeaponFireFrame {
        decision,
        trail: missile_trail_decision(weapon, no_projectile_trail),
        has_eject: registry.eject_kind(weapon) != 0,
        quad_sound: matches!(
            decision,
            FireDecision::QuadSound | FireDecision::QuadAndFlashSound(_)
        ),
        muzzle_time,
    })
}

/// `missileHitWall` outcome: wall impact (with surface sound) or skip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WallImpact {
    None,
    Wall { sound: i32 },
}

/// `missileHitWall` decision over the surface flags.
pub fn wall_impact_decision(surface_flags: i32) -> WallImpact {
    if no_impact(surface_flags) {
        WallImpact::None
    } else {
        WallImpact::Wall {
            sound: impact_sound(surface_flags),
        }
    }
}

/// `addViewWeapon` frame decision: hidden skips; otherwise the view
/// weapon carries the recoil-back origin and yaw/pitch follow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewWeaponFrame {
    pub visible: bool,
    pub origin_offset: [f64; 3],
}

/// `addViewWeapon` + `drawWeaponSelect` gate over the runtime state:
/// hidden skips; otherwise the view weapon carries the recoil-back
/// origin with the current yaw/pitch follow.
pub fn view_weapon_frame(runtime: &ClientWeaponRuntime, hidden: bool) -> ViewWeaponFrame {
    if hidden {
        return ViewWeaponFrame {
            visible: false,
            origin_offset: [0.0, 0.0, 0.0],
        };
    }
    ViewWeaponFrame {
        visible: true,
        origin_offset: runtime.origin_offset(),
    }
}

// --- ClientWeaponRuntime view-model state ---
// Port of `ClientWeaponRuntime` in `src/content/q3/presentation/weapons.ts`
// (extends `ClientWeaponSelection` with view-model recoil/attachment).

/// `ClientWeaponRuntime` host seam (view-model origin/hands).
pub trait ClientWeaponHost {
    fn time(&self) -> i32;
    /// Current view-weapon yaw/pitch offset (host view angles).
    fn view_yaw_pitch(&self) -> (f64, f64);
    /// Whether the view-weapon is hidden (host entity check).
    fn is_hidden(&self) -> bool;
    /// Emit a view-model muzzle event (host effect).
    fn emit_muzzle(&mut self, weapon: i32, powered: bool);
}

/// View-model state (pure).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewModelState {
    /// View-weapon recoil phase (0..255).
    pub recoil: u8,
    pub yaw_offset: f64,
    pub pitch_offset: f64,
    /// Last muzzle flash time.
    pub muzzle_time: i32,
}

impl Default for ViewModelState {
    fn default() -> Self {
        Self {
            recoil: 0,
            yaw_offset: 0.0,
            pitch_offset: 0.0,
            muzzle_time: 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ClientWeaponRuntime {
    selection: ClientWeaponSelection,
    view: ViewModelState,
}

impl ClientWeaponRuntime {
    pub fn new(selection: ClientWeaponSelection) -> Self {
        Self {
            selection,
            view: ViewModelState::default(),
        }
    }

    /// Recoil decay (one frame).
    pub fn step_recoil(&mut self, elapsed_ms: i32) {
        let steps = elapsed_ms.max(0) as u8;
        self.view.recoil = self.view.recoil.saturating_sub(steps);
    }

    /// Fire path: kicks recoil and timestamps muzzle.
    pub fn on_fire(&mut self, time: i32, weapon: i32) {
        self.view.recoil = self.view.recoil.wrapping_add(64);
        self.view.muzzle_time = time;
        let _ = weapon;
    }

    /// View-model origin offset for the frame.
    pub fn origin_offset(&self) -> [f64; 3] {
        // Recoil pushes the view model back (-z); yaw/pitch offsets from selection follow.
        let r = self.view.recoil as f64;
        let back = f(f(r * 0.05));
        [self.view.yaw_offset, self.view.pitch_offset, -back]
    }

    pub fn time(&self) -> i32 {
        self.selection.time
    }

    pub fn selection(&self) -> &ClientWeaponSelection {
        &self.selection
    }

    pub fn view(&self) -> &ViewModelState {
        &self.view
    }

    pub fn selection_mut(&mut self) -> &mut ClientWeaponSelection {
        &mut self.selection
    }

    /// Apply bot-follow gate (selection.follow short-circuits).
    pub fn follow(&self) -> bool {
        self.selection.follow
    }
}

// --- `emitWeaponImpact` / `emitRailTrail` / `emitPlasmaTrail` dispatch ---
// Host-loop dispatch over `RegisteredWeaponEffects` in
// `src/content/q3/presentation/weapons.ts`. Pure selection kinds first;
// the `emit_*` bodies are the real dispatch loop. Renderer/local-entity
// output stays host-bound through the `*_host` seams.

const PI: f64 = std::f64::consts::PI;
const DEG_TO_RAD: f64 = std::f64::consts::TAU / 360.0;

/// `qvmFloatToInt` (`core/numeric.ts`): fround then trunc, with
/// out-of-range saturation to the QVM sentinel.
pub fn float_to_int(value: f64) -> i32 {
    let stored = f(value);
    if (-2147483648.0..2147483648.0).contains(&stored) {
        stored.trunc() as i32
    } else {
        i32::MIN
    }
}

/// `bytes(color, scale, alpha)` in `weapons.ts`.
pub fn byte_color(color: [f64; 3], scale: f64, alpha: f64) -> [f64; 4] {
    [
        (float_to_int(f(color[0] * scale)) & 255) as f64,
        (float_to_int(f(color[1] * scale)) & 255) as f64,
        (float_to_int(f(color[2] * scale)) & 255) as f64,
        alpha,
    ]
}

fn v_add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])]
}

fn v_scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [f(a[0] * s), f(a[1] * s), f(a[2] * s)]
}

fn v_len(a: [f64; 3]) -> f64 {
    f(f(f(f(a[0] * a[0]) + f(a[1] * a[1])) + f(a[2] * a[2])).sqrt())
}

fn v_norm(a: [f64; 3]) -> [f64; 3] {
    let length = v_len(a);
    if length == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [a[0] / length, a[1] / length, a[2] / length]
    }
}

fn dot_staged(a: [f64; 3], b: [f64; 3]) -> f64 {
    f(f(f(a[0] * b[0]) + f(a[1] * b[1])) + f(a[2] * b[2]))
}

fn cross_staged(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        f(f(a[1] * b[2]) - f(a[2] * b[1])),
        f(f(a[2] * b[0]) - f(a[0] * b[2])),
        f(f(a[0] * b[1]) - f(a[1] * b[0])),
    ]
}

/// `perpendicularVector` (`core/math.ts`, binary32 staged, `float` rule).
pub fn perpendicular_vector(source: [f64; 3]) -> [f64; 3] {
    let (mut ax, mut ay, mut az) = (1.0, 0.0, 0.0);
    let mut minimum = 1.0;
    if source[0].abs() < minimum {
        minimum = source[0].abs();
        ax = 1.0;
        ay = 0.0;
        az = 0.0;
    }
    if source[1].abs() < minimum {
        minimum = source[1].abs();
        ax = 0.0;
        ay = 1.0;
        az = 0.0;
    }
    if source[2].abs() < minimum {
        ax = 0.0;
        ay = 0.0;
        az = 1.0;
    }
    let inv = f(1.0 / dot_staged(source, source));
    let distance = f(dot_staged(source, [ax, ay, az]) * inv);
    let px = f(ax - f(f(source[0] * inv) * distance));
    let py = f(ay - f(f(source[1] * inv) * distance));
    let pz = f(az - f(f(source[2] * inv) * distance));
    let p = [px, py, pz];
    let length = v_len(p);
    if length == 0.0 {
        return p;
    }
    let scale = f(1.0 / length);
    v_scale(p, scale)
}

/// `qvmRotatePointAroundVector` (`core/math.ts`, `vm` rule staging)
/// as imported in `weapons.ts` for the rail spiral axis.
pub fn rotate_point_vm(direction: [f64; 3], point: [f64; 3], degrees: f64) -> [f64; 3] {
    let radial = perpendicular_vector(direction);
    let vertical = cross_staged(radial, direction);
    let radians = f(f(f(f(degrees) * f(PI)) / 180.0));
    let cosine = f(radians.cos());
    let sine = f(radians.sin());
    let basis: [f64; 9] = [
        radial[0],
        vertical[0],
        direction[0],
        radial[1],
        vertical[1],
        direction[1],
        radial[2],
        vertical[2],
        direction[2],
    ];
    let z_rot: [f64; 9] = [cosine, sine, 0.0, -sine, cosine, 0.0, 0.0, 0.0, 1.0];
    let inverse: [f64; 9] = [
        radial[0],
        radial[1],
        radial[2],
        vertical[0],
        vertical[1],
        vertical[2],
        direction[0],
        direction[1],
        direction[2],
    ];
    fn mat_mul(a: [f64; 9], b: [f64; 9]) -> [f64; 9] {
        let mut out = [0.0; 9];
        for row in 0..3 {
            let arow = [a[row * 3], a[row * 3 + 1], a[row * 3 + 2]];
            for col in 0..3 {
                out[row * 3 + col] = dot_staged(arow, [b[col], b[3 + col], b[6 + col]]);
            }
        }
        out
    }
    let rotation = mat_mul(mat_mul(basis, z_rot), inverse);
    [
        dot_staged([rotation[0], rotation[1], rotation[2]], point),
        dot_staged([rotation[3], rotation[4], rotation[5]], point),
        dot_staged([rotation[6], rotation[7], rotation[8]], point),
    ]
}

/// `anglesToAxis` (`core/math.ts`, `float` rule): forward, left, up.
pub fn angles_to_axis(angles: [f64; 3]) -> [[f64; 3]; 3] {
    let yaw = f(angles[1] * DEG_TO_RAD);
    let pitch = f(angles[0] * DEG_TO_RAD);
    let roll = f(angles[2] * DEG_TO_RAD);
    let sy = f(yaw.sin());
    let cy = f(yaw.cos());
    let sp = f(pitch.sin());
    let cp = f(pitch.cos());
    let sr = f(roll.sin());
    let cr = f(roll.cos());
    let forward: [f64; 3] = [f(cp * cy), f(cp * sy), f(-sp)];
    let right: [f64; 3] = [
        f(f(f(-sr * sp) * cy) + f(-cr * -sy)),
        f(f(f(-sr * sp) * sy) + f(-cr * cy)),
        f(-sr * cp),
    ];
    let up: [f64; 3] = [
        f(f(f(cr * sp) * cy) + f(-sr * -sy)),
        f(f(f(cr * sp) * sy) + f(-sr * cy)),
        f(cr * cp),
    ];
    let left = v_scale(right, -1.0);
    [forward, left, up]
}

/// `transform(value, axis)` in `weapons.ts`.
pub fn axis_transform(value: [f64; 3], axis: [[f64; 3]; 3]) -> [f64; 3] {
    [
        dot_staged(value, [axis[0][0], axis[1][0], axis[2][0]]),
        dot_staged(value, [axis[0][1], axis[1][1], axis[2][1]]),
        dot_staged(value, [axis[0][2], axis[1][2], axis[2][2]]),
    ]
}

/// `emitWeaponImpact` model kind (`dishFlash` / `ringFlash` /
/// `bulletFlash` in TS).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImpactModel {
    Default,
    Dish,
    Ring,
    Bullet,
}

/// `emitWeaponImpact` mark shader kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImpactMark {
    None,
    Hole,
    Burn,
    Energy,
    Bullet,
}

/// `emitWeaponImpact` sound selection (media sounds resolved host-side;
/// `LightningHit` indexes `RegisteredWeaponEffects::lightning_hit_sounds`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImpactSoundSel {
    None,
    LightningHit(usize),
    Nail(i32),
    Prox,
    Rocket,
    Plasma,
    Chaingun(i32),
    Ricochet(usize),
}

/// `emitWeaponImpact` per-weapon selection over `RegisteredWeaponEffects`.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponImpactDecision {
    pub model: ImpactModel,
    pub shader: Option<SceneShader>,
    pub sound: ImpactSoundSel,
    pub mark: ImpactMark,
    pub radius: f64,
    pub light: f64,
    pub light_color: [f64; 3],
    pub sprite: bool,
    pub duration: i32,
    pub rocket_particle: bool,
    pub railgun: bool,
}

/// `emitWeaponImpact` switch over `RegisteredWeaponEffects`.
/// `rand` is the host `random.rand()` draw for the ricochet/lightning
/// picks; `sound_type` is `ImpactSound` (0/1/2).
pub fn weapon_impact_decision(
    missionpack: bool,
    weapon: i32,
    sound_type: i32,
    rand: i32,
    effects: &RegisteredWeaponEffects,
) -> WeaponImpactDecision {
    let mut d = WeaponImpactDecision {
        model: ImpactModel::Default,
        shader: None,
        sound: ImpactSoundSel::None,
        mark: ImpactMark::None,
        radius: 32.0,
        light: 0.0,
        light_color: [1.0, 1.0, 0.0],
        sprite: false,
        duration: 600,
        rocket_particle: false,
        railgun: false,
    };
    let r = rand & 3;
    let bang = if r < 2 {
        1
    } else if r == 2 {
        0
    } else {
        2
    };
    let impact_weapon = if !missionpack && (weapon == WP_PROX_LAUNCHER || weapon == WP_CHAINGUN) {
        0
    } else {
        weapon
    };
    match impact_weapon {
        WP_NAILGUN => {
            if missionpack {
                d.sound = ImpactSoundSel::Nail(sound_type);
            } else {
                d.sound = ImpactSoundSel::LightningHit(bang as usize);
            }
            d.mark = ImpactMark::Hole;
            d.radius = 12.0;
        }
        WP_LIGHTNING => {
            d.sound = ImpactSoundSel::LightningHit(bang as usize);
            d.mark = ImpactMark::Hole;
            d.radius = 12.0;
        }
        WP_PROX_LAUNCHER => {
            d.model = ImpactModel::Dish;
            d.shader = effects.grenade_explosion_shader.clone();
            d.sound = ImpactSoundSel::Prox;
            d.mark = ImpactMark::Burn;
            d.radius = 64.0;
            d.light = 300.0;
            d.sprite = true;
        }
        WP_GRENADE_LAUNCHER => {
            d.model = ImpactModel::Dish;
            d.shader = effects.grenade_explosion_shader.clone();
            d.sound = ImpactSoundSel::Rocket;
            d.mark = ImpactMark::Burn;
            d.radius = 64.0;
            d.light = 300.0;
            d.sprite = true;
        }
        WP_ROCKET_LAUNCHER => {
            d.model = ImpactModel::Dish;
            d.shader = effects.rocket_explosion_shader.clone();
            d.sound = ImpactSoundSel::Rocket;
            d.mark = ImpactMark::Burn;
            d.radius = 64.0;
            d.light = 300.0;
            d.sprite = true;
            d.duration = 1000;
            d.light_color = [1.0, 0.75, 0.0];
            d.rocket_particle = true;
        }
        WP_RAILGUN => {
            d.model = ImpactModel::Ring;
            d.shader = effects.rail_explosion_shader.clone();
            d.sound = ImpactSoundSel::Plasma;
            d.mark = ImpactMark::Energy;
            d.radius = 24.0;
            d.railgun = true;
        }
        WP_PLASMAGUN => {
            d.model = ImpactModel::Ring;
            d.shader = effects.plasma_explosion_shader.clone();
            d.sound = ImpactSoundSel::Plasma;
            d.mark = ImpactMark::Energy;
            d.radius = 16.0;
        }
        WP_BFG => {
            d.model = ImpactModel::Dish;
            d.shader = effects.bfg_explosion_shader.clone();
            d.sound = ImpactSoundSel::Rocket;
            d.mark = ImpactMark::Burn;
            d.radius = 32.0;
            d.sprite = true;
        }
        WP_SHOTGUN => {
            d.model = ImpactModel::Bullet;
            d.shader = effects.bullet_explosion_shader.clone();
            d.mark = ImpactMark::Bullet;
            d.radius = 4.0;
        }
        WP_CHAINGUN => {
            d.model = ImpactModel::Bullet;
            d.mark = ImpactMark::Bullet;
            d.sound = ImpactSoundSel::Chaingun(sound_type);
            d.radius = 8.0;
        }
        WP_MACHINEGUN => {
            d.model = ImpactModel::Bullet;
            d.shader = effects.bullet_explosion_shader.clone();
            d.mark = ImpactMark::Bullet;
            d.sound = ImpactSoundSel::Ricochet(if r < 2 {
                0
            } else if r == 2 {
                1
            } else {
                2
            });
            d.radius = 8.0;
        }
        _ => {
            if missionpack {
                d.sound = ImpactSoundSel::Nail(sound_type);
            } else {
                d.sound = ImpactSoundSel::LightningHit(bang as usize);
            }
            d.mark = ImpactMark::Hole;
            d.radius = 12.0;
        }
    }
    d
}

/// `emitWeaponImpact` host seam (`weapons.ts` `ClientWeaponHost` pick +
/// media pick). Sound handles are the `sound_handle` ints (0 = null).
pub trait WeaponImpactHost {
    fn rand(&mut self) -> i32;
    fn random(&mut self) -> f64;
    fn old_rocket(&self) -> bool;
    fn client_color1(&self, client_num: i32) -> [f64; 3];
    fn client_color2(&self, client_num: i32) -> [f64; 3];
    fn dish_model(&self) -> SceneModel;
    fn ring_model(&self) -> SceneModel;
    fn bullet_model(&self) -> SceneModel;
    fn hole_mark(&self) -> Option<SceneShader>;
    fn burn_mark(&self) -> Option<SceneShader>;
    fn energy_mark(&self) -> Option<SceneShader>;
    fn bullet_mark(&self) -> Option<SceneShader>;
    fn nail_hit_flesh(&self) -> i32;
    fn nail_hit_metal(&self) -> i32;
    fn nail_hit(&self) -> i32;
    fn prox_explosion_sound(&self) -> i32;
    fn rocket_explosion_sound(&self) -> i32;
    fn plasma_explosion_sound(&self) -> i32;
    fn chaingun_hit_flesh(&self) -> i32;
    fn chaingun_hit_metal(&self) -> i32;
    fn chaingun_hit(&self) -> i32;
    fn ricochet(&self, index: usize) -> i32;
    fn start_sound(&mut self, origin: [f64; 3], handle: i32);
    #[allow(clippy::too_many_arguments)]
    fn make_explosion(
        &mut self,
        origin: [f64; 3],
        direction: [f64; 3],
        model: SceneModel,
        shader: Option<SceneShader>,
        duration: i32,
        sprite: bool,
        light: f64,
        light_color: [f64; 3],
    );
    #[allow(clippy::too_many_arguments)]
    fn explosion_particle(
        &mut self,
        origin: [f64; 3],
        velocity: [f64; 3],
        duration: i32,
        size_start: f64,
        size_end: f64,
    );
    #[allow(clippy::too_many_arguments)]
    fn impact_mark(
        &mut self,
        shader: Option<SceneShader>,
        origin: [f64; 3],
        direction: [f64; 3],
        orientation: f64,
        color: [f64; 4],
        alpha_fade: bool,
        radius: f64,
    );
}

/// `emitWeaponImpact` in `weapons.ts`: host-loop dispatch over the
/// registered effects for one wall impact.
#[allow(clippy::too_many_arguments)]
pub fn emit_weapon_impact<H: WeaponImpactHost>(
    host: &mut H,
    missionpack: bool,
    effects: &RegisteredWeaponEffects,
    weapon: i32,
    client_num: i32,
    origin: [f64; 3],
    direction: [f64; 3],
    sound_type: i32,
) {
    let rand = host.rand();
    let d = weapon_impact_decision(missionpack, weapon, sound_type, rand, effects);
    if d.rocket_particle && !host.old_rocket() {
        host.explosion_particle(
            v_add(origin, v_scale(direction, 24.0)),
            v_scale(direction, 64.0),
            1400,
            20.0,
            30.0,
        );
    }
    let handle = match d.sound {
        ImpactSoundSel::None => 0,
        ImpactSoundSel::LightningHit(index) => effects.lightning_hit_sounds[index],
        ImpactSoundSel::Nail(IMPACT_FLESH) => host.nail_hit_flesh(),
        ImpactSoundSel::Nail(IMPACT_METAL) => host.nail_hit_metal(),
        ImpactSoundSel::Nail(_) => host.nail_hit(),
        ImpactSoundSel::Prox => host.prox_explosion_sound(),
        ImpactSoundSel::Rocket => host.rocket_explosion_sound(),
        ImpactSoundSel::Plasma => host.plasma_explosion_sound(),
        ImpactSoundSel::Chaingun(IMPACT_FLESH) => host.chaingun_hit_flesh(),
        ImpactSoundSel::Chaingun(IMPACT_METAL) => host.chaingun_hit_metal(),
        ImpactSoundSel::Chaingun(_) => host.chaingun_hit(),
        ImpactSoundSel::Ricochet(index) => host.ricochet(index),
    };
    if handle != 0 {
        host.start_sound(origin, handle);
    }
    if d.model != ImpactModel::Default {
        let model = match d.model {
            ImpactModel::Dish => host.dish_model(),
            ImpactModel::Ring => host.ring_model(),
            ImpactModel::Bullet => host.bullet_model(),
            ImpactModel::Default => unreachable!(),
        };
        let light_color = if d.railgun {
            host.client_color1(client_num)
        } else {
            d.light_color
        };
        host.make_explosion(
            origin,
            direction,
            model,
            d.shader.clone(),
            d.duration,
            d.sprite,
            d.light,
            light_color,
        );
    }
    let mark = match d.mark {
        ImpactMark::None => None,
        ImpactMark::Hole => host.hole_mark(),
        ImpactMark::Burn => host.burn_mark(),
        ImpactMark::Energy => host.energy_mark(),
        ImpactMark::Bullet => host.bullet_mark(),
    };
    let color = if d.railgun {
        let c = host.client_color2(client_num);
        [c[0], c[1], c[2], 1.0]
    } else {
        [1.0, 1.0, 1.0, 1.0]
    };
    let orientation = f(host.random() * 360.0);
    host.impact_mark(
        mark,
        origin,
        direction,
        orientation,
        color,
        d.mark == ImpactMark::Energy,
        d.radius,
    );
}

/// `emitRailTrail` rail-core leg (`localEntities.allocate("fade-rgb")`).
#[derive(Clone, Debug, PartialEq)]
pub struct RailCoreEmission {
    pub start_time: i32,
    pub end_time: i32,
    pub life_rate: f64,
    pub shader_time: f64,
    pub custom_shader: Option<SceneShader>,
    pub origin: [f64; 3],
    pub old_origin: [f64; 3],
    pub shader_rgba: [f64; 4],
    pub color: [f64; 4],
}

/// `emitRailTrail` one spiral ring leg.
#[derive(Clone, Debug, PartialEq)]
pub struct RailRingEmission {
    pub start_time: i32,
    pub end_time: i32,
    pub life_rate: f64,
    pub shader_time: f64,
    pub radius: f64,
    pub custom_shader: Option<SceneShader>,
    pub shader_rgba: [f64; 4],
    pub color: [f64; 4],
    pub position: [f64; 3],
    pub velocity: [f64; 3],
}

/// `emitRailTrail` host seam (`weapons.ts` `ClientWeaponHost` pick).
pub trait RailTrailHost {
    fn old_rail(&self) -> bool;
    fn rail_trail_time(&self) -> f64;
    fn client_color1(&self, client_num: i32) -> [f64; 3];
    fn client_color2(&self, client_num: i32) -> [f64; 3];
    fn emit_core(&mut self, emission: &RailCoreEmission);
    fn emit_ring(&mut self, emission: &RailRingEmission);
}

/// `emitRailTrail` in `weapons.ts`: rail core plus the spiral ring loop.
/// `start` is the TS mutable vector (`start.z -= 4` applies locally).
pub fn emit_rail_trail<H: RailTrailHost>(
    host: &mut H,
    time: i32,
    effects: &RegisteredWeaponEffects,
    client_num: i32,
    start: [f64; 3],
    end: [f64; 3],
) {
    let color1 = host.client_color1(client_num);
    let color2 = host.client_color2(client_num);
    // `start.z = f(start.z - 4)` on the TS mutable vector.
    let start = [start[0], start[1], f(start[2] - 4.0)];
    let delta = [
        f(end[0] - start[0]),
        f(end[1] - start[1]),
        f(end[2] - start[2]),
    ];
    let length = rail_trail_length(start, end);
    let direction = v_norm(delta);
    let temp = perpendicular_vector(direction);
    let axis: Vec<[f64; 3]> = (0..36)
        .map(|i| rotate_point_vm(direction, temp, (i as f64) * 10.0))
        .collect();
    let end_time = float_to_int(f(f(time as f64) + host.rail_trail_time()));
    let life_rate = f(1.0 / f((end_time - time) as f64));
    let shader_time = f(f(time as f64) / 1000.0);
    let (origin, old_origin) = if host.old_rail() {
        (v_add(start, [0.0, 0.0, -8.0]), v_add(end, [0.0, 0.0, -8.0]))
    } else {
        (start, end)
    };
    host.emit_core(&RailCoreEmission {
        start_time: time,
        end_time,
        life_rate,
        shader_time,
        custom_shader: effects.rail_core_shader.clone(),
        origin,
        old_origin,
        shader_rgba: byte_color(color1, 255.0, 255.0),
        color: [
            f(color1[0] * f(0.75)),
            f(color1[1] * f(0.75)),
            f(color1[2] * f(0.75)),
            1.0,
        ],
    });
    if host.old_rail() {
        return;
    }
    let mut move_point = v_add(start, v_scale(direction, 20.0));
    let step = v_scale(direction, 5.0);
    let mut skip = -1.0;
    let mut j = 18usize;
    let mut i = 0.0;
    while i < length {
        if i != skip {
            skip = f(i + 5.0);
            let side = axis[j];
            let ring_end = time + ((i as i32) >> 1) + 600;
            host.emit_ring(&RailRingEmission {
                start_time: time,
                end_time: ring_end,
                life_rate: f(1.0 / f((ring_end - time) as f64)),
                shader_time,
                radius: f(1.1),
                custom_shader: effects.rail_rings_shader.clone(),
                shader_rgba: byte_color(color2, 255.0, 255.0),
                color: [
                    f(color2[0] * f(0.75)),
                    f(color2[1] * f(0.75)),
                    f(color2[2] * f(0.75)),
                    1.0,
                ],
                position: v_add(move_point, v_scale(side, 4.0)),
                velocity: v_scale(side, 6.0),
            });
        }
        move_point = v_add(move_point, step);
        j = (j + 1) % 36;
        i = f(i + 5.0);
    }
}

/// `emitPlasmaTrail` sprite leg (`localEntities.allocate("move-scale-fade")`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlasmaTrailEmission {
    pub start_time: i32,
    pub end_time: i32,
    pub tumble: bool,
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub shader_time: f64,
    pub radius: f64,
    pub custom_shader: Option<SceneShader>,
    pub bounce_factor: f64,
    pub shader_rgba: [f64; 4],
    pub color: [f64; 4],
    pub angles_base: [f64; 3],
    pub angles_delta: [f64; 3],
}

/// `emitPlasmaTrail` host seam (`weapons.ts` `ClientWeaponHost` pick).
pub trait PlasmaTrailHost {
    fn no_projectile_trail(&self) -> bool;
    fn old_plasma(&self) -> bool;
    fn crandom(&mut self) -> f64;
    fn rand(&mut self) -> i32;
    fn point_contents(&self, point: [f64; 3]) -> i32;
    fn flash_dlight_color(&self, weapon: i32) -> [f64; 3];
    fn emit_sprite(&mut self, emission: &PlasmaTrailEmission);
}

/// `emitPlasmaTrail` in `weapons.ts`: gated sprite emission over the
/// registered rail-rings shader and the weapon flash color.
pub fn emit_plasma_trail<H: PlasmaTrailHost>(
    host: &mut H,
    time: i32,
    origin: [f64; 3],
    angles: [f64; 3],
    weapon: i32,
    effects: &RegisteredWeaponEffects,
) {
    if host.no_projectile_trail() || host.old_plasma() {
        return;
    }
    let velocity = [
        f(60.0 - f(120.0 * host.crandom())),
        f(40.0 - f(80.0 * host.crandom())),
        f(100.0 - f(200.0 * host.crandom())),
    ];
    let axis = angles_to_axis(angles);
    let position = v_add(origin, axis_transform([2.0, 2.0, 2.0], axis));
    let water = if host.point_contents(position) & CONTENTS_WATER != 0 {
        f(0.1)
    } else {
        1.0
    };
    let color = host.flash_dlight_color(weapon);
    let angles_base = [
        (host.rand() & 31) as f64,
        (host.rand() & 31) as f64,
        (host.rand() & 31) as f64,
    ];
    host.emit_sprite(&PlasmaTrailEmission {
        start_time: time,
        end_time: (time + 600),
        tumble: true,
        position,
        velocity: v_scale(axis_transform(velocity, axis), water),
        shader_time: f(f(time as f64) / 1000.0),
        radius: f(0.25),
        custom_shader: effects.rail_rings_shader.clone(),
        bounce_factor: f(0.3),
        shader_rgba: byte_color(color, 63.0, 63.0),
        color: [
            f(color[0] * f(0.2)),
            f(color[1] * f(0.2)),
            f(color[2] * f(0.2)),
            f(0.25),
        ],
        angles_base,
        angles_delta: [1.0, 0.5, 0.0],
    });
}

#[cfg(test)]
mod parity_tests {
    use super::*;

    #[test]
    fn fire_weapon_decision_plays_quad_and_flash_together_and_impact_sounds_match() {
        let reg = ClientWeaponMediaRegistry::new("missionpack", "missionpack").unwrap();
        assert_eq!(
            fire_weapon_decision(WP_MACHINEGUN, &reg, 1 << 1, 0, 3).unwrap(),
            FireDecision::QuadAndFlashSound(3)
        );
        let frame = fire_weapon_frame(WP_MACHINEGUN, &reg, 1 << 1, 0, 3, false, 1000).unwrap();
        assert!(frame.quad_sound);
        assert_eq!(frame.decision, FireDecision::QuadAndFlashSound(3));

        let effects = RegisteredWeaponEffects::default();
        let cg = weapon_impact_decision(true, WP_CHAINGUN, IMPACT_METAL, 3, &effects);
        assert_eq!(cg.sound, ImpactSoundSel::Chaingun(IMPACT_METAL));

        // Machinegun maps rand & 3 (0,1,2,3) into 0,0,1,2 — never 3.
        for r in 0..=3 {
            let mg = weapon_impact_decision(true, WP_MACHINEGUN, 0, r, &effects);
            match mg.sound {
                ImpactSoundSel::Ricochet(idx) => assert!(idx <= 2),
                other => panic!("expected Ricochet(0..=2), got {:?}", other),
            }
        }
    }
}
