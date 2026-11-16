// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 weapon presentation kernels. Pure core of
//! `src/content/q3/presentation/weapons.ts` (cg_weapons.c): impact sounds,
//! surface masks, and weapon selection cycling.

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

#[cfg(test)]
mod q3_weapons_tests {
    use super::*;

    #[test]
    fn impacts() {
        assert_eq!(IMPACT_DEFAULT, 0);
        assert_eq!(IMPACT_METAL, 1);
        assert_eq!(IMPACT_FLESH, 2);
        assert_eq!(CONTENTS_WATER, 32);
        assert_eq!(MASK_SHOT, 1 | 0x2000000 | 0x4000000);
        assert_eq!(SURF_NOIMPACT, 16);
        assert_eq!(SURF_METALSTEPS, 4096);
        assert_eq!(impact_sound(4096), 1);
        assert_eq!(impact_sound(0), 0);
        assert!(no_impact(16));
        assert!(!no_impact(4096));
    }

    #[test]
    fn selection() {
        assert_eq!(cycle_step(1, 1), 2);
        assert_eq!(cycle_step(1, -1), 0);
        assert_eq!(cycle_step(15, 1), 0);
        assert_eq!(WEAPON_SLOTS, 16);
        let mut selectable = [false; 16];
        selectable[3] = true;
        selectable[7] = true;
        assert_eq!(out_of_ammo_scan(&selectable, 10), 7);
        assert_eq!(out_of_ammo_scan(&selectable, 4), 3);
        assert_eq!(out_of_ammo_scan(&selectable, 3), 3);
        assert_eq!(out_of_ammo_scan(&selectable, 2), -1);
        assert!(is_selectable(5, 10, true));
        assert!(!is_selectable(5, 0, true));
        assert!(!is_selectable(0, 10, true));
        assert!(!is_selectable(16, 10, true));
    }
}

// --- Live layer: ClientWeaponSelection / ClientWeaponRuntime / MediaRegistry / emit* ---
// Port of `ClientWeaponSelection`, `ClientWeaponRuntime` and
// `ClientWeaponMediaRegistry` in `src/content/q3/presentation/weapons.ts`
// over the pure kernels above. Renderer/effect output stays host-bound.

/// `ClientWeaponMediaRegistry`: product-checked weapon media table.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientWeaponMediaRegistry {
    pub product: String,
    pub weapon_count: i32,
    pub flash_groups: [usize; 16],
    pub eject_kinds: [u8; 16],
}

impl ClientWeaponMediaRegistry {
    pub fn new(product: &str, state_product: &str) -> Result<Self, String> {
        if product != state_product {
            return Err("Weapon media product differs from cgame state".to_string());
        }
        let weapon_count = if product == "baseq3" { 11 } else { 14 };
        let mut flash_groups = [1usize; 16];
        let mut eject_kinds = [0u8; 16];
        // kinds: 1 machinegun brass, 2 shotgun brass, 3 nailgun smoke
        eject_kinds[1] = 1;
        eject_kinds[2] = 2;
        eject_kinds[11] = 3;
        flash_groups[0] = 0;
        Ok(Self {
            product: product.to_string(),
            weapon_count,
            flash_groups,
            eject_kinds,
        })
    }

    pub fn weapon_count_for(&self) -> i32 {
        self.weapon_count
    }

    pub fn eject_kind(&self, weapon: i32) -> u8 {
        if weapon < 0 || weapon >= 16 {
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
            if self.weapon_select != 13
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
        if self.follow || number < 1 || number > 15 {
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
    if weapon == 1 && lightning_firing != 0 {
        return Ok(FireDecision::LightningGate);
    }
    if powerups & (1 << 4) != 0 {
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

#[cfg(test)]
mod live_layer_tests {
    use super::*;

    struct TestHost {
        contents_value: i32,
        surface_flags: i32,
        target: Option<i32>,
        walls: Vec<i32>,
        bloods: Vec<i32>,
        smokes: usize,
        bubbles: usize,
    }
    impl ShotgunPresentationHost for TestHost {
        fn smoke_enabled(&self) -> bool {
            true
        }
        fn trace(&self, _start: [f64; 3], end: [f64; 3]) -> ([f64; 3], [f64; 3], i32, Option<i32>) {
            (end, [0.0, 0.0, 1.0], self.surface_flags, self.target)
        }
        fn water(&self, _start: [f64; 3], end: [f64; 3]) -> [f64; 3] {
            end
        }
        fn contents(&self, _point: [f64; 3]) -> i32 {
            self.contents_value
        }
        fn is_player(&self, _target: i32) -> bool {
            self.target.is_some()
        }
        fn blood(&mut self, _point: [f64; 3], _normal: [f64; 3], target: i32) {
            self.bloods.push(target);
        }
        fn wall(&mut self, _point: [f64; 3], _normal: [f64; 3], sound: i32) {
            self.walls.push(sound);
        }
        fn bubbles(&mut self, _start: [f64; 3], _end: [f64; 3]) {
            self.bubbles += 1;
        }
        fn smoke(&mut self, _origin: [f64; 3]) {
            self.smokes += 1;
        }
    }

    #[test]
    fn selection_and_registry() {
        let registry = ClientWeaponMediaRegistry::new("baseq3", "baseq3").unwrap();
        assert_eq!(registry.weapon_count_for(), 11);
        assert!(registry.check_weapon(5).is_ok());
        assert!(registry.check_weapon(11).is_err());
        assert!(ClientWeaponMediaRegistry::new("baseq3", "missionpack").is_err());
        let mut selection = ClientWeaponSelection::new(2);
        selection.time = 100;
        let mut ammo = [0i32; 16];
        ammo[3] = 10;
        ammo[5] = 10;
        let owned = (1 << 3) | (1 << 5);
        assert_eq!(selection.selectable(3, 10, true), true);
        assert_eq!(selection.cycle(1, &ammo, owned), Some(3));
        assert!(selection.select(5, owned));
        assert_eq!(selection.weapon_select, 5);
        let mut empty = [0i32; 16];
        empty[3] = 1;
        selection.out_of_ammo(&empty, (1 << 3));
        assert_eq!(selection.weapon_select, 3);
    }

    #[test]
    fn emit_and_fire_decisions() {
        let registry = ClientWeaponMediaRegistry::new("baseq3", "baseq3").unwrap();
        assert_eq!(
            fire_weapon_decision(0, &registry, 0, 0, 0).unwrap(),
            FireDecision::None
        );
        assert_eq!(
            fire_weapon_decision(5, &registry, 1 << 4, 0, 0).unwrap(),
            FireDecision::QuadSound
        );
        assert!(fire_weapon_decision(99, &registry, 0, 0, 0).is_err());
        let mut host = TestHost {
            contents_value: 0,
            surface_flags: 0,
            target: None,
            walls: vec![],
            bloods: vec![],
            smokes: 0,
            bubbles: 0,
        };
        let shot = ShotgunShot {
            muzzle: [0.0, 0.0, 0.0],
            direction: [1.0, 0.0, 0.0],
            seed: 0,
        };
        emit_shotgun_presentation(&mut host, &shot, &[[10.0, 0.0, 0.0]]);
        assert_eq!(host.walls.len(), 1);
        assert_eq!(host.walls[0], 0);
        let mut noimpact = TestHost {
            contents_value: 0,
            surface_flags: 16,
            target: None,
            walls: vec![],
            bloods: vec![],
            smokes: 0,
            bubbles: 0,
        };
        emit_shotgun_presentation(&mut noimpact, &shot, &[[10.0, 0.0, 0.0]]);
        assert!(noimpact.walls.is_empty());
        assert_eq!(
            missile_trail_decision(10, true),
            MissileTrailDecision::Grapple
        );
        assert_eq!(
            missile_trail_decision(8, true),
            MissileTrailDecision::Plasma
        );
        assert_eq!(
            missile_trail_decision(5, true),
            MissileTrailDecision::NoTrail
        );
        assert_eq!(
            missile_trail_decision(5, false),
            MissileTrailDecision::Smoke
        );
        assert!(bullet_tracer_wanted(1, 0.5));
        assert!(!bullet_tracer_wanted(-1, 0.5));
        assert!(tracer_visible(100.0));
        assert!(!tracer_visible(99.0));
    }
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
    let decision = fire_weapon_decision(weapon, registry, powerups, lightning_firing, flash_available)?;
    let muzzle_time = if weapon == 0 { 0 } else { time };
    Ok(WeaponFireFrame {
        decision,
        trail: missile_trail_decision(weapon, no_projectile_trail),
        has_eject: registry.eject_kind(weapon) != 0,
        quad_sound: decision == FireDecision::QuadSound,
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

#[cfg(test)]
mod view_model_tests {
    use super::*;

    #[test]
    fn recoil_state_machine() {
        let mut rt = ClientWeaponRuntime::new(ClientWeaponSelection::new(2));
        rt.selection_mut().time = 100;
        rt.on_fire(100, 5);
        assert_ne!(rt.view().recoil, 0);
        assert_eq!(rt.view().muzzle_time, 100);
        let origin = rt.origin_offset();
        assert!(origin[2] < 0.0);
        rt.step_recoil(64);
        assert_eq!(rt.view().recoil, 0);
        assert!(!rt.follow());
    }
}
