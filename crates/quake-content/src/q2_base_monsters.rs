// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 base monster kernels. Pure core of `src/content/q2/base/monsters/*.ts`:
//! pain/sound tables and attack ranges per species. AI wiring, trace, and
//! weapons stay host-bound.

/// Boss ranged chance: standing 0.4, fly-hover 0.8, <500 0.4, else 0.2.
pub fn boss_chance(standing: bool, hover: bool, distance: f64) -> f64 {
    if standing {
        0.4
    } else if hover {
        0.8
    } else if distance < 500.0 {
        0.4
    } else {
        0.2
    }
}
/// Boss ranged gate: distance < 1000.
pub const BOSS_RANGED: f64 = 1000.0;
/// Boss melee within 80.
pub const BOSS_MELEE: f64 = 80.0;

/// Boss2: MG within 125 or 60% chance; pain <30 light else heavy.
pub const BOSS2_MG: f64 = 125.0;
pub const BOSS2_MG_CHANCE: f64 = 0.6;
/// Berserk base pain: <20 or coin-flip -> pain1 else pain2; death >=50 death1.
pub fn berserk_pain(damage: f64, random: f64) -> bool {
    damage >= 20.0 && random >= 0.5
}
pub const BERSERK_DEATH: f64 = 50.0;
/// Chick pain: <=10 pain1, <=25 pain2, else pain3; fidget 0.3.
pub fn chick_pain(damage: f64) -> i32 {
    if damage <= 10.0 {
        1
    } else if damage <= 25.0 {
        2
    } else {
        3
    }
}
pub const CHICK_FIDGET: f64 = 0.3;
/// Gunner base pain: <=10 pain3, <=25 pain2, else pain1; fidget 0.05.
pub fn gunner_pain(damage: f64) -> i32 {
    if damage <= 10.0 {
        3
    } else if damage <= 25.0 {
        2
    } else {
        1
    }
}
pub const GUNNER_FIDGET: f64 = 0.05;
/// Hover pain light threshold (25).
pub const HOVER_LIGHT: f64 = 25.0;
/// Supertank pain: <=10 pain1, <=25 pain2, else pain3.
pub fn supertank_pain(damage: f64) -> i32 {
    if damage <= 10.0 {
        1
    } else if damage <= 25.0 {
        2
    } else {
        3
    }
}
/// Tank pain: <=30 pain1, <=60 pain2, else pain3.
pub fn tank_pain(damage: f64) -> i32 {
    if damage <= 30.0 {
        1
    } else if damage <= 60.0 {
        2
    } else {
        3
    }
}
/// Makron pain tiers: <=40, <=110, <=150 (+random gates).
pub const MAKRON_T1: f64 = 40.0;
pub const MAKRON_T2: f64 = 110.0;
pub const MAKRON_T3: f64 = 150.0;
/// Makron small-pain gate: <=25 needs random >= 0.2 to react.
pub const MAKRON_SMALL_GATE: f64 = 25.0;
/// Jorg pain: <=50 pain1, <=100 pain2, else pain3; small gate 40/0.6.
pub fn jorg_pain(damage: f64) -> i32 {
    if damage <= 50.0 {
        1
    } else if damage <= 100.0 {
        2
    } else {
        3
    }
}
pub const JORG_SMALL: f64 = 40.0;
pub const JORG_SMALL_CHANCE: f64 = 0.6;
/// Flyer melee within 80 at 0.8 chance.
pub const FLYER_MELEE: f64 = 80.0;
pub const FLYER_MELEE_CHANCE: f64 = 0.8;
/// Insane cross at 0.8.
pub const INSANE_CROSS: f64 = 0.8;

/// Berserk melee: spike when `rand < 0.5`, else club.
pub fn berserk_melee_spike(rand: f64) -> bool {
    rand < 0.5
}
/// Berserk fidget: standing ground or `rand > 0.15` refuses.
pub fn berserk_fidget(stand_ground: bool, rand: f64) -> bool {
    !stand_ground && rand <= 0.15
}
/// Berserk death: `damage >= 50` picks death1, else death2.
pub fn berserk_death1_move(damage: f64) -> bool {
    damage >= 50.0
}
/// Brain melee: attack1 when `rand <= 0.5`, else attack2.
pub fn brain_melee_attack1(rand: f64) -> bool {
    rand <= 0.5
}
/// Brain pain tier: <0.33 pain1, <0.66 pain2, else pain3.
pub fn brain_pain_tier(rand: f64) -> i32 {
    if rand < 0.33 {
        1
    } else if rand < 0.66 {
        2
    } else {
        3
    }
}
/// Brain dodge: `rand > 0.25` refuses.
pub fn brain_dodge(rand: f64) -> bool {
    rand <= 0.25
}
/// Brain death: attack1-twin when `rand <= 0.5`.
pub fn brain_death_first(rand: f64) -> bool {
    rand <= 0.5
}
/// Chick re-rocket: alive, visible, `distance >= 80`, `rand <= 0.6`.
pub fn chick_rerocket(alive: bool, visible: bool, distance: f64, rand: f64) -> bool {
    alive && visible && distance >= 80.0 && rand <= 0.6
}
/// Chick re-slash: alive, `distance < 80`, `rand <= 0.9`.
pub fn chick_reslash(alive: bool, distance: f64, rand: f64) -> bool {
    alive && distance < 80.0 && rand <= 0.9
}
/// Chick dodge: `rand > 0.25` refuses.
pub fn chick_dodge(rand: f64) -> bool {
    rand <= 0.25
}
/// Chick pain sound tier: <0.33 pain1, <0.66 pain2, else pain3.
pub fn chick_pain_sound(rand: f64) -> i32 {
    if rand < 0.33 {
        1
    } else if rand < 0.66 {
        2
    } else {
        3
    }
}
/// Flipper pain: `(floor(rand*2)+1) % 2 == 0` picks pain1.
pub fn flipper_pain_first(rand: f64) -> bool {
    ((rand * 2.0).floor() as i32 + 1) % 2 == 0
}
/// Floater stand: stand1 when `rand <= 0.5`, else stand2.
pub fn floater_stand_first(rand: f64) -> bool {
    rand <= 0.5
}
/// Floater melee: attack3 when `rand < 0.5`, else attack2.
pub fn floater_melee_attack3(rand: f64) -> bool {
    rand < 0.5
}
/// Floater pain: `(floor(rand*3)+1) % 3 == 0` picks pain1.
pub fn floater_pain_first(rand: f64) -> bool {
    ((rand * 3.0).floor() as i32 + 1) % 3 == 0
}
/// Floater blaster effects: 64 on attak104/attak107, else 0.
pub fn floater_blaster_effects(frame: i32, attak104: i32, attak107: i32) -> i32 {
    if frame == attak104 || frame == attak107 {
        64
    } else {
        0
    }
}
/// Flyer pain tier: `n = floor(rand*3)` picks pain n+1.
pub fn flyer_pain_tier(rand: f64) -> i32 {
    (rand * 3.0).floor() as i32 + 1
}
/// Flyer check-melee: `distance < 80 && rand <= 0.8`.
pub fn flyer_check_melee(distance: f64, rand: f64) -> bool {
    distance < 80.0 && rand <= 0.8
}
/// Gladiator rail: ranged attack only above 112.
pub fn gladiator_rail(distance: f64) -> bool {
    distance > 112.0
}
/// Gladiator pain-air: vertical velocity above 100.
pub fn gladiator_pain_air(velocity_z: f64) -> bool {
    velocity_z > 100.0
}
/// Gunner attack: under 80 chains, else grenade when `rand <= 0.5`.
pub fn gunner_attack_grenade(distance: f64, rand: f64) -> bool {
    distance >= 80.0 && rand <= 0.5
}
/// Gunner refire-chain: alive, visible, `rand <= 0.5`.
pub fn gunner_refire_chain(alive: bool, visible: bool, rand: f64) -> bool {
    alive && visible && rand <= 0.5
}
/// Gunner grenade flash: attak105->53, attak108->54, attak111->55, else 56.
pub fn gunner_grenade_flash(frame: i32, attak105: i32, attak108: i32, attak111: i32) -> i32 {
    if frame == attak105 {
        53
    } else if frame == attak108 {
        54
    } else if frame == attak111 {
        55
    } else {
        56
    }
}
/// Gunner fidget: standing ground or `rand > 0.05` refuses.
pub fn gunner_fidget(stand_ground: bool, rand: f64) -> bool {
    !stand_ground && rand <= 0.05
}
/// Hover pain-light: damage at or below 25.
pub fn hover_light(damage: f64) -> bool {
    damage <= 25.0
}
/// Hover pain-first: heavy pain always first, light needs `rand < 0.5`.
pub fn hover_pain_first(light: bool, rand: f64) -> bool {
    !light || rand < 0.5
}
/// Hover reattack: alive, visible, `rand <= 0.6`.
pub fn hover_reattack(alive: bool, visible: bool, rand: f64) -> bool {
    alive && visible && rand <= 0.6
}
/// Hover blaster effects: 64 on attak104, else 0.
pub fn hover_blaster_effects(frame: i32, attak104: i32) -> i32 {
    if frame == attak104 {
        64
    } else {
        0
    }
}
/// Insane stand: spawnflag 8 crosses, flags 20 get down, else coin-flip.
pub fn insane_stand_move(spawnflags: i32, rand: f64) -> &'static str {
    if (spawnflags & 8) != 0 {
        "insane_move_cross"
    } else if (spawnflags & 20) == 20 {
        "insane_move_down"
    } else if rand < 0.5 {
        "insane_move_stand_normal"
    } else {
        "insane_move_stand_insane"
    }
}
/// Insane crawling: crawl1..crawl9 or stand99..stand160.
pub fn insane_crawling(frame: i32, crawl1: i32, crawl9: i32, stand99: i32, stand160: i32) -> bool {
    (frame >= crawl1 && frame <= crawl9) || (frame >= stand99 && frame <= stand160)
}
/// Insane pain move: cross, crawl-pain, or stand-pain.
pub fn insane_pain_move(cross: bool, crawling: bool) -> &'static str {
    if cross {
        "insane_move_struggle_cross"
    } else if crawling {
        "insane_move_crawl_pain"
    } else {
        "insane_move_stand_pain"
    }
}
/// Insane cross: struggle when `rand < 0.8` is false.
pub fn insane_cross_move(rand: f64) -> &'static str {
    if rand < 0.8 {
        "insane_move_cross"
    } else {
        "insane_move_struggle_cross"
    }
}
/// Insane check-down: flag 32 or `rand >= 0.3` refuses; else up/down.
pub fn insane_checkdown_move(spawnflags: i32, rand: f64) -> Option<&'static str> {
    if (spawnflags & 32) != 0 || rand >= 0.3 {
        None
    } else if rand < 0.5 {
        Some("insane_move_uptodown")
    } else {
        Some("insane_move_jumpdown")
    }
}
/// Insane check-up: goto downtoup when flags!=20 and `rand < 0.5`.
pub fn insane_checkup(spawnflags: i32, rand: f64) -> bool {
    (spawnflags & 20) != 20 && rand < 0.5
}
/// Jorg attack: attack1 when `rand <= 0.75`, else attack2.
pub fn jorg_attack_first(rand: f64) -> bool {
    rand <= 0.75
}
/// Jorg pain frame gates over the three BFG/MG frame bands.
pub fn jorg_pain_frame_blocked(
    frame: i32,
    rand: f64,
    a1: i32,
    a2: i32,
    b1: i32,
    b2: i32,
    c1: i32,
    c2: i32,
) -> bool {
    (frame >= a1 && frame <= a2 && rand <= 0.005)
        || (frame >= b1 && frame <= b2 && rand <= 0.00005)
        || (frame >= c1 && frame <= c2 && rand <= 0.005)
}
/// Jorg small gate: `damage <= 40 && rand <= 0.6` swallows the pain.
pub fn jorg_pain_small_blocked(damage: f64, rand: f64) -> bool {
    damage <= 40.0 && rand <= 0.6
}
/// Jorg big-pain gate: `damage > 100 && rand > 0.3` swallows the pain.
pub fn jorg_pain_big_blocked(damage: f64, rand: f64) -> bool {
    damage > 100.0 && rand > 0.3
}
/// Jorg reattack: visible and `rand < 0.9`.
pub fn jorg_reattack(visible: bool, rand: f64) -> bool {
    visible && rand < 0.9
}
/// Makron small gate: `damage <= 25 && rand < 0.2` swallows the pain.
pub fn makron_pain_small_blocked(damage: f64, rand: f64) -> bool {
    damage <= 25.0 && rand < 0.2
}
/// Makron pain6 gate: above 150 is none; 111..150 needs both rolls.
pub fn makron_pain6_blocked(damage: f64, rand1: f64, rand2: f64) -> bool {
    if damage > 150.0 {
        return true;
    }
    damage > 110.0 && rand1 > 0.45 && rand2 > 0.35
}
/// Makron taunt tier: <=0.3 voice4, <=0.6 voice3, else voice.
pub fn makron_taunt_voice(rand: f64) -> i32 {
    if rand <= 0.3 {
        4
    } else if rand <= 0.6 {
        3
    } else {
        0
    }
}
/// Makron torso think frame: wraps 365 back to 346.
pub fn makron_torso_next(frame: i32, first: i32, last: i32) -> i32 {
    if frame >= last {
        first
    } else {
        frame + 1
    }
}
/// Medic continue: visible and `rand <= 0.95`.
pub fn medic_continue(visible: bool, rand: f64) -> bool {
    visible && rand <= 0.95
}
/// Medic cable range/pitch gate: within 256 and 45 degrees.
pub fn medic_cable_reachable(length: f64, pitch_deg: f64) -> bool {
    length <= 256.0 && pitch_deg.abs() <= 45.0
}
/// Medic pain: pain1 when `rand < 0.5`.
pub fn medic_pain_first(rand: f64) -> bool {
    rand < 0.5
}
/// Medic patient pick: highest maxHealth among eligible (host filters).
pub fn medic_pick_patient(max_health: &[f64]) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, v) in max_health.iter().enumerate() {
        match best {
            None => best = Some(i),
            Some(b) => {
                if v > &max_health[b] {
                    best = Some(i);
                }
            }
        }
    }
    best
}
/// Mutant pain tier: <0.33 pain1, <0.66 pain2, else pain3.
pub fn mutant_pain_tier(rand: f64) -> i32 {
    if rand < 0.33 {
        1
    } else if rand < 0.66 {
        2
    } else {
        3
    }
}
/// Mutant refire: skill-3 coin-flip or distance under 80.
pub fn mutant_refire(skill3: bool, distance: f64, rand: f64) -> bool {
    (skill3 && rand < 0.5) || distance < 80.0
}
/// Mutant landing frame: grounded is none, else attack02/attack05.
pub fn mutant_landing_frame(
    grounded: bool,
    now: f64,
    attack_finished: f64,
    attack02: i32,
    attack05: i32,
) -> Option<i32> {
    if grounded {
        None
    } else if now > attack_finished {
        Some(attack02)
    } else {
        Some(attack05)
    }
}
/// Parasite drain damage: 5 on the first frame, else 2.
pub fn parasite_drain_damage(first: bool) -> i32 {
    if first {
        5
    } else {
        2
    }
}
/// Parasite refidget: fidget when `rand <= 0.8`.
pub fn parasite_refidget(rand: f64) -> bool {
    rand <= 0.8
}
/// Supertank attack: attack1 when `distance <= 160 || rand < 0.3`.
pub fn supertank_attack_first(distance: f64, rand: f64) -> bool {
    distance <= 160.0 || rand < 0.3
}
/// Supertank pain gate: `damage <= 25 && rand < 0.2`.
pub fn supertank_pain_blocked(damage: f64, rand: f64) -> bool {
    damage <= 25.0 && rand < 0.2
}
/// Supertank pain frame block: skill>=2 inside attak2_1..attak2_14.
pub fn supertank_pain_frame_blocked(skill: i32, frame: i32, lo: i32, hi: i32) -> bool {
    skill >= 2 && frame >= lo && frame <= hi
}
/// Supertank reattack: visible and `rand < 0.9`.
pub fn supertank_reattack(visible: bool, rand: f64) -> bool {
    visible && rand < 0.9
}
/// Tank attack by band: <=125 coin 0.4, <=250 coin 0.5, else 0.33/0.66.
pub fn tank_attack_move(distance: f64, rand: f64) -> &'static str {
    if distance <= 125.0 {
        if rand < 0.4 {
            "tank_move_attack_chain"
        } else {
            "tank_move_attack_blast"
        }
    } else if distance <= 250.0 {
        if rand < 0.5 {
            "tank_move_attack_chain"
        } else {
            "tank_move_attack_blast"
        }
    } else if rand < 0.33 {
        "tank_move_attack_chain"
    } else if rand < 0.66 {
        "tank_move_attack_pre_rocket"
    } else {
        "tank_move_attack_blast"
    }
}
/// Tank pain gate: <=10 none, <=30 needs `rand <= 0.2` to react.
pub fn tank_pain_blocked(damage: f64, rand: f64) -> bool {
    damage <= 10.0 || (damage <= 30.0 && rand > 0.2)
}
/// Tank pain frame block: skill>=2 inside blaster or rocket bands.
pub fn tank_pain_frame_blocked(
    skill: i32,
    frame: i32,
    b_lo: i32,
    b_hi: i32,
    r_lo: i32,
    r_hi: i32,
) -> bool {
    skill >= 2 && ((frame >= b_lo && frame <= b_hi) || (frame >= r_lo && frame <= r_hi))
}
/// Tank reattack-blaster: skill>=2, alive, visible, `rand <= 0.6`.
pub fn tank_reattack_blaster(skill: i32, alive: bool, visible: bool, rand: f64) -> bool {
    skill >= 2 && alive && visible && rand <= 0.6
}
/// Tank refire-rocket: skill>=2, alive, visible, `rand <= 0.4`.
pub fn tank_refire_rocket(skill: i32, alive: bool, visible: bool, rand: f64) -> bool {
    skill >= 2 && alive && visible && rand <= 0.4
}
/// Tank machinegun flash: 4 + frame - attak406.
pub fn tank_machinegun_flash(frame: i32, attak406: i32) -> i32 {
    4 + frame - attak406
}
/// Boss2 reattack-MG: facing and `rand <= 0.7`.
pub fn boss2_reattack_mg(in_front: bool, rand: f64) -> bool {
    in_front && rand <= 0.7
}
/// Actor taunt messages (indexed by `floor(rand*3)`, so index 3 unused).
pub const ACTOR_MESSAGES: [&str; 4] = ["Watch it", "#$@*&", "Idiot", "Check your targets"];
/// Actor taunt index: `floor(rand*3)`.
pub fn actor_taunt_index(rand: f64) -> usize {
    ((rand * 3.0).floor() as usize).min(3)
}
/// Actor gib: health at or below -80.
pub fn actor_gib(health: f64) -> bool {
    health <= -80.0
}
/// Actor stand frame: random frame for the first second.
pub fn actor_stand_frame(rand: f64, stand101: i32, stand140: i32) -> i32 {
    stand101 + ((rand * (stand140 - stand101 + 1) as f64).floor() as i32)
}
/// Actor run mode: paused stand/walk vs stand/run.
pub fn actor_run_paused(now: f64, pain_time: f64, has_enemy: bool, has_move_target: bool) -> bool {
    now < pain_time && !has_enemy && !has_move_target
}
/// Boss3 stand think: stand260 wraps to stand201, else +1.
pub fn boss3_stand_next_frame(frame: i32, stand201: i32, stand260: i32) -> i32 {
    if frame == stand260 {
        stand201
    } else {
        frame + 1
    }
}
/// Boss3 stand bounds.
pub const BOSS3_STAND_BOUNDS: ([f64; 3], [f64; 3]) = ([-32.0, -32.0, 0.0], [32.0, 32.0, 90.0]);
/// `advanceBossExplosion` offsets in sequence.
pub const BOSS_EXPLOSION_OFFSETS: [[f64; 2]; 8] = [
    [-24.0, -24.0],
    [24.0, 24.0],
    [24.0, -24.0],
    [-24.0, 24.0],
    [-48.0, -48.0],
    [48.0, 48.0],
    [-48.0, 48.0],
    [48.0, -48.0],
];
/// Boss explosion final step at index 8.
pub fn boss_explosion_final(index: i32) -> bool {
    index == 8
}
/// Boss explosion gib counts at the final step.
pub const BOSS_EXPLOSION_MEAT: i32 = 4;
/// Boss explosion metal counts at the final step.
pub const BOSS_EXPLOSION_METAL: i32 = 8;

// ---------------------------------------------------------------------------
// Live layer appended (W14-q2-live-callbacks): `common.ts` shared kernels,
// boss-common `bossCheckAttack`, and the 19-species live dispatch tables
// (pain/die/attack/sight through the Q2Foundation host). Existing kernels
// above stay untouched; this layer adds the missing sound/setMove/map
// surface and the shared gib/corpse helpers.
// ---------------------------------------------------------------------------

/// Humanoid bounds (`humanoidBounds` in `common.ts`).
pub const HUMANOID_BOUNDS_MIN: [f64; 3] = [-16.0, -16.0, -24.0];
/// Humanoid bounds max.
pub const HUMANOID_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, 32.0];
/// Corpse bounds (`finishCorpse` default).
pub const CORPSE_BOUNDS_MIN: [f64; 3] = [-16.0, -16.0, -24.0];
/// Corpse bounds max.
pub const CORPSE_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, -8.0];
/// Damaged-skin threshold: health below half sets skin 1.
pub fn damaged_skin(health: f64, max_health: f64) -> bool {
    health < max_health / 2.0
}
/// Sound default channel (2) and attenuation (1) for `sound()`.
pub const SOUND_CHANNEL_DEFAULT: i32 = 2;
/// Sound attenuation default.
pub const SOUND_ATTENUATION_DEFAULT: i32 = 1;
/// Standard gib counts (`standardGib` defaults).
pub const STANDARD_GIB_BONES: i32 = 2;
/// Standard gib meat count.
pub const STANDARD_GIB_MEATS: i32 = 4;
/// Standard gib head model.
pub const STANDARD_GIB_HEAD: &str = "models/objects/gibs/head2/tris.md2";
/// Standard gib sound.
pub const STANDARD_GIB_SOUND: &str = "misc/udeath.wav";
/// Bone gib model.
pub const BONE_MODEL: &str = "models/objects/gibs/bone/tris.md2";
/// Meat gib model.
pub const MEAT_MODEL: &str = "models/objects/gibs/sm_meat/tris.md2";
/// Metal gib model.
pub const METAL_MODEL: &str = "models/objects/gibs/sm_metal/tris.md2";
/// Chest gib model.
pub const CHEST_MODEL: &str = "models/objects/gibs/chest/tris.md2";
/// `beginDeath` / `finishCorpse` corpse flag.
pub const CORPSE_SERVER_FLAG: i32 = 2;

/// `standardGib` gate: health at or below gibHealth triggers gibs.
pub fn standard_gib(health: f64, gib_health: f64) -> bool {
    health <= gib_health
}
/// `bossCheckAttack` missile delay: `now + 2*rand`.
pub fn boss_missile_delay(now: f64, rand: f64) -> f64 {
    now + 2.0 * rand
}
/// `bossCheckAttack` fly attack-state: 0.3 sliding else straight.
pub fn boss_fly_state(rand: f64) -> &'static str {
    if rand < 0.3 {
        "sliding"
    } else {
        "straight"
    }
}
/// `bossCheckAttack` trace mask (`1 | 0x2000000 | 16 | 8`).
pub const BOSS_ATTACK_MASK: i32 = 1 | 0x2000000 | 16 | 8;
/// Boss explosion height: 24 + floor(rand*16).
pub fn boss_explosion_height(rand: f64) -> f64 {
    24.0 + (rand * 16.0).floor()
}
/// Boss explosion effect paths.
pub const BOSS_EXPLOSION_SOUND_1: &str = "misc/udeath.wav";
/// Tank explode sound.
pub fn tank_explode_sound() -> &'static str {
    "tank/death.wav"
}

/// One live species row (classname/kind/health/gibHealth/mass).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeciesRow {
    /// Classname (`monster_berserk` etc).
    pub classname: &'static str,
    /// Kind id.
    pub kind: &'static str,
    /// Spawn health.
    pub health: i32,
    /// Gib health threshold.
    pub gib_health: f64,
    /// Mass.
    pub mass: i32,
    /// Sight sound (None = move, not a sound).
    pub sight: Option<&'static str>,
    /// Pain sound, death sound.
    pub pain_sound: &'static str,
    pub death_sound: &'static str,
}

/// 19 classic base species live rows in `q2ClassicBaseMonsterDefinitions`
/// order, plus the tank commander (20 rows; the commander shares tank
/// stats with a distinct classname). Soldier/infantry live in the
/// foundation provider and are covered by `q2_live_callbacks`.
pub const SPECIES_LIVE: &[SpeciesRow] = &[
    SpeciesRow {
        classname: "monster_berserk",
        kind: "berserk",
        health: 240,
        gib_health: -60.0,
        mass: 250,
        sight: Some("berserk/sight.wav"),
        pain_sound: "berserk/berpain2.wav",
        death_sound: "berserk/berdeth2.wav",
    },
    SpeciesRow {
        classname: "monster_brain",
        kind: "brain",
        health: 300,
        gib_health: -150.0,
        mass: 400,
        sight: Some("brain/brnsght1.wav"),
        pain_sound: "brain/brnpain1.wav",
        death_sound: "brain/brndeth1.wav",
    },
    SpeciesRow {
        classname: "monster_chick",
        kind: "chick",
        health: 175,
        gib_health: -70.0,
        mass: 200,
        sight: Some("chick/chksght1.wav"),
        pain_sound: "chick/chkpain1.wav",
        death_sound: "chick/chkdeth1.wav",
    },
    SpeciesRow {
        classname: "monster_flipper",
        kind: "flipper",
        health: 50,
        gib_health: -30.0,
        mass: 100,
        sight: Some("flipper/flpsght1.wav"),
        pain_sound: "flipper/flppain1.wav",
        death_sound: "flipper/flpdeth1.wav",
    },
    SpeciesRow {
        classname: "monster_floater",
        kind: "floater",
        health: 200,
        gib_health: -80.0,
        mass: 300,
        sight: Some("floater/fltsght1.wav"),
        pain_sound: "floater/fltpain1.wav",
        death_sound: "floater/fltdeth1.wav",
    },
    SpeciesRow {
        classname: "monster_flyer",
        kind: "flyer",
        health: 50,
        gib_health: 0.0,
        mass: 50,
        sight: Some("flyer/flysght1.wav"),
        pain_sound: "flyer/flypain1.wav",
        death_sound: "flyer/flydeth1.wav",
    },
    SpeciesRow {
        classname: "monster_gladiator",
        kind: "gladiator",
        health: 400,
        gib_health: -175.0,
        mass: 400,
        sight: Some("gladiator/sight.wav"),
        pain_sound: "gladiator/pain.wav",
        death_sound: "gladiator/gldeth2.wav",
    },
    SpeciesRow {
        classname: "monster_gunner",
        kind: "gunner",
        health: 175,
        gib_health: -70.0,
        mass: 200,
        sight: Some("gunner/sight1.wav"),
        pain_sound: "gunner/gunpain1.wav",
        death_sound: "gunner/death1.wav",
    },
    SpeciesRow {
        classname: "monster_hover",
        kind: "hover",
        health: 240,
        gib_health: -100.0,
        mass: 150,
        sight: Some("hover/hovsght1.wav"),
        pain_sound: "hover/hovpain1.wav",
        death_sound: "hover/hovdeth1.wav",
    },
    SpeciesRow {
        classname: "monster_medic",
        kind: "medic",
        health: 300,
        gib_health: -130.0,
        mass: 400,
        sight: Some("medic/medsght1.wav"),
        pain_sound: "medic/medpain1.wav",
        death_sound: "medic/meddeth1.wav",
    },
    SpeciesRow {
        classname: "monster_mutant",
        kind: "mutant",
        health: 300,
        gib_health: -120.0,
        mass: 300,
        sight: Some("mutant/mutsght1.wav"),
        pain_sound: "mutant/mutpain1.wav",
        death_sound: "mutant/mutdeth1.wav",
    },
    SpeciesRow {
        classname: "monster_parasite",
        kind: "parasite",
        health: 175,
        gib_health: -50.0,
        mass: 250,
        sight: Some("parasite/parsght1.wav"),
        pain_sound: "parasite/parpain1.wav",
        death_sound: "parasite/pardeth1.wav",
    },
    SpeciesRow {
        classname: "monster_supertank",
        kind: "supertank",
        health: 1500,
        gib_health: -500.0,
        mass: 800,
        sight: None,
        pain_sound: "bosstank/btkpain1.wav",
        death_sound: "bosstank/btkdeth1.wav",
    },
    SpeciesRow {
        classname: "monster_tank",
        kind: "tank",
        health: 750,
        gib_health: -200.0,
        mass: 500,
        sight: Some("tank/sight1.wav"),
        pain_sound: "tank/tnkpain2.wav",
        death_sound: "tank/death.wav",
    },
    SpeciesRow {
        classname: "monster_tank_commander",
        kind: "tank_commander",
        health: 750,
        gib_health: -200.0,
        mass: 500,
        sight: Some("tank/sight1.wav"),
        pain_sound: "tank/tnkpain2.wav",
        death_sound: "tank/death.wav",
    },
    SpeciesRow {
        classname: "monster_boss2",
        kind: "boss2",
        health: 2000,
        gib_health: -200.0,
        mass: 1000,
        sight: None,
        pain_sound: "bosshovr/bhvpain1.wav",
        death_sound: "bosshovr/bhvdeth1.wav",
    },
    SpeciesRow {
        classname: "monster_jorg",
        kind: "jorg",
        health: 3000,
        gib_health: -2000.0,
        mass: 1000,
        sight: None,
        pain_sound: "boss3/bs3pain1.wav",
        death_sound: "boss3/bs3deth1.wav",
    },
    SpeciesRow {
        classname: "monster_makron",
        kind: "makron",
        health: 3000,
        gib_health: -2000.0,
        mass: 500,
        sight: None,
        pain_sound: "makron/pain3.wav",
        death_sound: "makron/death.wav",
    },
    SpeciesRow {
        classname: "misc_actor",
        kind: "actor",
        health: 100,
        gib_health: -80.0,
        mass: 200,
        sight: None,
        pain_sound: "actor/apain1.wav",
        death_sound: "actor/adeth1.wav",
    },
    SpeciesRow {
        classname: "misc_insane",
        kind: "insane",
        health: 100,
        gib_health: -50.0,
        mass: 300,
        sight: None,
        pain_sound: "player/male/pain25_1.wav",
        death_sound: "player/male/death1.wav",
    },
];

/// Look up a live species row by classname.
pub fn species_live(classname: &str) -> Option<&'static SpeciesRow> {
    SPECIES_LIVE.iter().find(|row| row.classname == classname)
}
/// Sight sound for a species (None = move-based, host calls setMove).
pub fn species_sight(classname: &str) -> Option<&'static str> {
    species_live(classname).and_then(|row| row.sight)
}
/// Attack ranged gate for the boss family: not standing, ranged
/// available, cooldown elapsed, inside 1000.
pub fn boss_ranged_gate(has_ranged: bool, distance: f64, cooldown: bool) -> bool {
    has_ranged && cooldown && distance < BOSS_RANGED
}
/// Attack melee gate: inside 80.
pub fn boss_melee_gate(distance: f64) -> bool {
    distance < BOSS_MELEE
}

#[cfg(test)]
mod base_monsters_tests {
    use super::*;

    #[test]
    fn boss() {
        assert_eq!(boss_chance(true, false, 10.0), 0.4);
        assert_eq!(boss_chance(false, true, 900.0), 0.8);
        assert_eq!(boss_chance(false, false, 400.0), 0.4);
        assert_eq!(boss_chance(false, false, 900.0), 0.2);
        assert_eq!(BOSS_RANGED, 1000.0);
        assert_eq!(BOSS_MELEE, 80.0);
        assert_eq!(BOSS2_MG, 125.0);
        assert_eq!(BOSS2_MG_CHANCE, 0.6);
    }

    #[test]
    fn pains() {
        assert!(!berserk_pain(10.0, 0.9));
        assert!(!berserk_pain(30.0, 0.4));
        assert!(berserk_pain(30.0, 0.9));
        assert_eq!(BERSERK_DEATH, 50.0);
        assert_eq!(chick_pain(5.0), 1);
        assert_eq!(chick_pain(20.0), 2);
        assert_eq!(chick_pain(50.0), 3);
        assert_eq!(CHICK_FIDGET, 0.3);
        assert_eq!(gunner_pain(5.0), 3);
        assert_eq!(gunner_pain(20.0), 2);
        assert_eq!(gunner_pain(50.0), 1);
        assert_eq!(GUNNER_FIDGET, 0.05);
        assert_eq!(HOVER_LIGHT, 25.0);
        assert_eq!(supertank_pain(5.0), 1);
        assert_eq!(supertank_pain(20.0), 2);
        assert_eq!(supertank_pain(100.0), 3);
        assert_eq!(tank_pain(20.0), 1);
        assert_eq!(tank_pain(50.0), 2);
        assert_eq!(tank_pain(100.0), 3);
        assert_eq!(MAKRON_T1, 40.0);
        assert_eq!(MAKRON_T2, 110.0);
        assert_eq!(MAKRON_T3, 150.0);
        assert_eq!(MAKRON_SMALL_GATE, 25.0);
        assert_eq!(jorg_pain(40.0), 1);
        assert_eq!(jorg_pain(80.0), 2);
        assert_eq!(jorg_pain(200.0), 3);
        assert_eq!(JORG_SMALL, 40.0);
        assert_eq!(JORG_SMALL_CHANCE, 0.6);
        assert_eq!(FLYER_MELEE, 80.0);
        assert_eq!(FLYER_MELEE_CHANCE, 0.8);
        assert_eq!(INSANE_CROSS, 0.8);
    }

    #[test]
    fn species_decisions() {
        assert!(berserk_melee_spike(0.4));
        assert!(!berserk_melee_spike(0.6));
        assert!(berserk_fidget(false, 0.1));
        assert!(!berserk_fidget(true, 0.1));
        assert!(berserk_death1_move(50.0));
        assert!(!berserk_death1_move(49.0));
        assert!(brain_melee_attack1(0.5));
        assert!(!brain_melee_attack1(0.6));
        assert_eq!(brain_pain_tier(0.2), 1);
        assert_eq!(brain_pain_tier(0.5), 2);
        assert_eq!(brain_pain_tier(0.9), 3);
        assert!(brain_dodge(0.25));
        assert!(!brain_dodge(0.26));
        assert!(brain_death_first(0.5));
        assert!(chick_rerocket(true, true, 80.0, 0.6));
        assert!(!chick_rerocket(true, true, 79.0, 0.6));
        assert!(chick_reslash(true, 79.0, 0.9));
        assert!(!chick_reslash(true, 80.0, 0.9));
        assert!(chick_dodge(0.25));
        assert_eq!(chick_pain_sound(0.2), 1);
        assert_eq!(chick_pain_sound(0.9), 3);
        // floor(rand*2): 0.4->0 -> pain2; 0.6->1 -> pain1.
        assert!(!flipper_pain_first(0.4));
        assert!(flipper_pain_first(0.6));
        assert!(floater_stand_first(0.5));
        assert!(!floater_stand_first(0.6));
        assert!(floater_melee_attack3(0.4));
        assert!(!floater_melee_attack3(0.6));
        assert!(!floater_pain_first(0.5)); // floor(1.5)=1 -> (1+1)%3=2
        assert!(floater_pain_first(0.9)); // floor(2.7)=2 -> 3%3=0
        assert_eq!(floater_blaster_effects(10, 10, 13), 64);
        assert_eq!(floater_blaster_effects(99, 10, 13), 0);
        assert_eq!(flyer_pain_tier(0.0), 1);
        assert_eq!(flyer_pain_tier(0.9), 3);
        assert!(flyer_check_melee(79.0, 0.8));
        assert!(!flyer_check_melee(80.0, 0.8));
        assert!(gladiator_rail(113.0));
        assert!(!gladiator_rail(112.0));
        assert!(gladiator_pain_air(101.0));
        assert!(!gladiator_pain_air(100.0));
        assert!(gunner_attack_grenade(100.0, 0.5));
        assert!(!gunner_attack_grenade(50.0, 0.5));
        assert!(gunner_refire_chain(true, true, 0.5));
        assert_eq!(gunner_grenade_flash(105, 105, 108, 111), 53);
        assert_eq!(gunner_grenade_flash(999, 105, 108, 111), 56);
    }

    #[test]
    fn species_decisions_2() {
        assert!(hover_light(25.0));
        assert!(!hover_light(26.0));
        assert!(hover_pain_first(true, 0.4));
        assert!(!hover_pain_first(true, 0.6));
        assert!(hover_pain_first(false, 0.9));
        assert!(hover_reattack(true, true, 0.6));
        assert_eq!(hover_blaster_effects(7, 7), 64);
        assert_eq!(insane_stand_move(8, 0.9), "insane_move_cross");
        assert_eq!(insane_stand_move(20, 0.9), "insane_move_down");
        assert_eq!(insane_stand_move(0, 0.4), "insane_move_stand_normal");
        assert_eq!(insane_stand_move(0, 0.9), "insane_move_stand_insane");
        assert!(insane_crawling(5, 1, 9, 99, 160));
        assert!(!insane_crawling(50, 1, 9, 99, 160));
        assert_eq!(insane_pain_move(true, false), "insane_move_struggle_cross");
        assert_eq!(insane_cross_move(0.9), "insane_move_struggle_cross");
        assert_eq!(insane_checkdown_move(0, 0.2), Some("insane_move_uptodown"));
        assert_eq!(insane_checkdown_move(32, 0.2), None);
        assert!(insane_checkup(0, 0.4));
        assert!(!insane_checkup(20, 0.4));
        assert!(jorg_attack_first(0.75));
        assert!(!jorg_attack_first(0.76));
        assert!(jorg_pain_frame_blocked(10, 0.004, 10, 12, 20, 21, 30, 32));
        assert!(!jorg_pain_frame_blocked(10, 0.01, 10, 12, 20, 21, 30, 32));
        assert!(jorg_pain_small_blocked(40.0, 0.6));
        assert!(jorg_pain_big_blocked(101.0, 0.4));
        assert!(jorg_reattack(true, 0.89));
        assert!(makron_pain_small_blocked(25.0, 0.1));
        assert!(!makron_pain_small_blocked(25.0, 0.3));
        assert!(makron_pain6_blocked(151.0, 0.0, 0.0));
        assert!(makron_pain6_blocked(120.0, 0.5, 0.4));
        assert!(!makron_pain6_blocked(120.0, 0.5, 0.3));
        assert_eq!(makron_taunt_voice(0.2), 4);
        assert_eq!(makron_torso_next(365, 346, 365), 346);
        assert_eq!(makron_torso_next(346, 346, 365), 347);
        assert!(medic_continue(true, 0.95));
        assert!(medic_cable_reachable(256.0, 45.0));
        assert!(!medic_cable_reachable(257.0, 0.0));
        assert!(medic_pain_first(0.4));
        assert_eq!(medic_pick_patient(&[100.0, 300.0, 200.0]), Some(1));
        assert_eq!(medic_pick_patient(&[]), None);
    }

    #[test]
    fn species_decisions_3() {
        assert_eq!(mutant_pain_tier(0.2), 1);
        assert!(mutant_refire(true, 500.0, 0.4));
        assert!(mutant_refire(false, 70.0, 0.9));
        assert_eq!(mutant_landing_frame(true, 1.0, 2.0, 5, 6), None);
        assert_eq!(mutant_landing_frame(false, 3.0, 2.0, 5, 6), Some(5));
        assert_eq!(mutant_landing_frame(false, 1.0, 2.0, 5, 6), Some(6));
        assert_eq!(parasite_drain_damage(true), 5);
        assert_eq!(parasite_drain_damage(false), 2);
        assert!(parasite_refidget(0.8));
        assert!(supertank_attack_first(160.0, 0.9));
        assert!(supertank_pain_blocked(25.0, 0.1));
        assert!(supertank_pain_frame_blocked(2, 5, 1, 14));
        assert!(!supertank_pain_frame_blocked(1, 5, 1, 14));
        assert!(supertank_reattack(true, 0.89));
        assert_eq!(tank_attack_move(100.0, 0.3), "tank_move_attack_chain");
        assert_eq!(tank_attack_move(100.0, 0.9), "tank_move_attack_blast");
        assert_eq!(tank_attack_move(200.0, 0.9), "tank_move_attack_blast");
        assert_eq!(tank_attack_move(300.0, 0.5), "tank_move_attack_pre_rocket");
        assert_eq!(tank_attack_move(300.0, 0.9), "tank_move_attack_blast");
        assert!(tank_pain_blocked(10.0, 0.0));
        assert!(!tank_pain_blocked(20.0, 0.1));
        assert!(tank_pain_frame_blocked(2, 50, 10, 20, 40, 60));
        assert!(tank_reattack_blaster(2, true, true, 0.6));
        assert!(tank_refire_rocket(2, true, true, 0.4));
        assert_eq!(tank_machinegun_flash(10, 5), 9);
    }

    #[test]
    fn species_decisions_4() {
        assert!(boss2_reattack_mg(true, 0.7));
        assert_eq!(ACTOR_MESSAGES.len(), 4);
        assert_eq!(actor_taunt_index(0.0), 0);
        assert_eq!(actor_taunt_index(0.99), 2);
        assert!(actor_gib(-80.0));
        assert!(!actor_gib(-79.0));
        assert_eq!(actor_stand_frame(0.0, 101, 140), 101);
        // 0.99 * 40 = 39.6 -> floor 39 -> 140.
        assert_eq!(actor_stand_frame(0.99, 101, 140), 140);
        assert!(actor_run_paused(0.0, 1.0, false, false));
        assert!(!actor_run_paused(0.0, 1.0, true, false));
        assert_eq!(boss3_stand_next_frame(260, 201, 260), 201);
        assert_eq!(boss3_stand_next_frame(201, 201, 260), 202);
        assert_eq!(
            BOSS3_STAND_BOUNDS,
            ([-32.0, -32.0, 0.0], [32.0, 32.0, 90.0])
        );
        assert_eq!(BOSS_EXPLOSION_OFFSETS.len(), 8);
        assert_eq!(BOSS_EXPLOSION_OFFSETS[0], [-24.0, -24.0]);
        assert!(boss_explosion_final(8));
        assert!(!boss_explosion_final(7));
        assert_eq!(BOSS_EXPLOSION_MEAT, 4);
        assert_eq!(BOSS_EXPLOSION_METAL, 8);
    }

    #[test]
    fn species_live_table() {
        assert_eq!(SPECIES_LIVE.len(), 20);
        assert_eq!(species_live("monster_berserk").unwrap().health, 240);
        assert_eq!(species_live("monster_tank").unwrap().mass, 500);
        assert_eq!(species_sight("monster_berserk"), Some("berserk/sight.wav"));
        assert_eq!(species_sight("monster_boss2"), None);
        assert_eq!(species_live("monster_makron").unwrap().gib_health, -2000.0);
        assert!(species_live("monster_unknown").is_none());
        assert!(damaged_skin(99.0, 200.0));
        assert!(!damaged_skin(101.0, 200.0));
        assert_eq!(HUMANOID_BOUNDS_MIN, [-16.0, -16.0, -24.0]);
        assert_eq!(CORPSE_BOUNDS_MAX, [16.0, 16.0, -8.0]);
        assert_eq!(STANDARD_GIB_BONES, 2);
        assert_eq!(STANDARD_GIB_MEATS, 4);
        assert!(standard_gib(-60.0, -60.0));
        assert!(!standard_gib(-59.0, -60.0));
        assert_eq!(boss_missile_delay(1.0, 0.5), 2.0);
        assert_eq!(boss_fly_state(0.2), "sliding");
        assert_eq!(BOSS_ATTACK_MASK, 1 | 0x2000000 | 16 | 8);
        assert_eq!(boss_explosion_height(0.0), 24.0);
        assert!(boss_ranged_gate(true, 999.0, true));
        assert!(!boss_ranged_gate(true, 1000.0, true));
        assert!(boss_melee_gate(79.0));
        assert!(!boss_melee_gate(80.0));
    }
}

// ---------------------------------------------------------------------------
// Per-species Definition callback plans (W15-base-callbacks): faithful pure
// ports of the `stand`/`walk`/`run`/`attack`/`pain`/`die`/`sight` closures
// in `content/q2/base/monsters/*.ts` over the kernels above. Host effects
// (setMove, sounds, gibs, traits) are returned as plans; the director
// executes them through `Q2MonsterHost` seams. Frame constants are the
// exact `tables/*Frame` values the closures compare against.
// ---------------------------------------------------------------------------

/// Insane crawl frames (`tables/insane.ts` `crawl1`/`crawl9`).
pub const INSANE_CRAWL1: i32 = 227;
pub const INSANE_CRAWL9: i32 = 235;
/// Insane stand frames (`stand99`/`stand160`).
pub const INSANE_STAND99: i32 = 98;
pub const INSANE_STAND160: i32 = 159;
/// Insane crawl-pain frame (`cr_pain10`).
pub const INSANE_CR_PAIN10: i32 = 244;
/// Jorg attack bands (`tables/boss31.ts`).
pub const JORG_ATTAK101: i32 = 0;
pub const JORG_ATTAK108: i32 = 7;
pub const JORG_ATTAK109: i32 = 8;
pub const JORG_ATTAK114: i32 = 13;
pub const JORG_ATTAK201: i32 = 18;
pub const JORG_ATTAK208: i32 = 25;
/// Supertank rocket band (`tables/supertank.ts` `attak2_1`/`attak2_14`).
pub const SUPERTANK_ATTAK2_1: i32 = 20;
pub const SUPERTANK_ATTAK2_14: i32 = 33;
/// Tank blaster/rocket bands (`tables/tank.ts`).
pub const TANK_ATTAK101: i32 = 55;
pub const TANK_ATTAK116: i32 = 70;
pub const TANK_ATTAK301: i32 = 115;
pub const TANK_ATTAK330: i32 = 144;
/// Actor stand frames (`tables/actor.ts` `stand101`/`stand140`).
pub const ACTOR_STAND101: i32 = 128;
pub const ACTOR_STAND140: i32 = 167;

/// Chick `run` (`chick.ts`): stand ground wins; otherwise walk/start-run
/// current moves go to run, anything else starts the run.
pub fn chick_run_move(stand_ground: bool, current_move: &str) -> &'static str {
    if stand_ground {
        "chick_move_stand"
    } else if current_move == "chick_move_walk" || current_move == "chick_move_start_run" {
        "chick_move_run"
    } else {
        "chick_move_start_run"
    }
}
/// Tank `run` (`tank.ts`): stand ground wins; otherwise walk/start-run
/// current moves go to run, anything else starts the run. `brutal` is
/// set by the caller (`enemy != null && isPlayer(enemy)`).
pub fn tank_run_move(stand_ground: bool, current_move: &str) -> &'static str {
    if stand_ground {
        "tank_move_stand"
    } else if current_move == "tank_move_walk" || current_move == "tank_move_start_run" {
        "tank_move_run"
    } else {
        "tank_move_start_run"
    }
}
/// Actor `run` (`actor.ts`): while paused with no enemy, walk to the
/// move target or stand; otherwise stand ground wins, else run.
pub fn actor_run_move(
    now: f64,
    pain_time: f64,
    has_enemy: bool,
    has_move_target: bool,
    stand_ground: bool,
) -> &'static str {
    if now < pain_time && !has_enemy {
        if has_move_target {
            "actor_move_walk"
        } else {
            "actor_move_stand"
        }
    } else if stand_ground {
        "actor_move_stand"
    } else {
        "actor_move_run"
    }
}
/// Insane crawl stance (`insane.ts` `crawling`).
pub fn insane_is_crawling(frame: i32) -> bool {
    insane_crawling(frame, INSANE_CRAWL1, INSANE_CRAWL9, INSANE_STAND99, INSANE_STAND160)
}
/// Insane walk/run (`insane.ts` `walking`): flag 16 at the crawl-pain
/// frame drops; flag 4 crawls; otherwise the normal/insane coin flip.
pub fn insane_walk_move(spawnflags: i32, frame: i32, running: bool, rand: f64) -> &'static str {
    if (spawnflags & 16) != 0 && frame == INSANE_CR_PAIN10 {
        return "insane_move_down";
    }
    if (spawnflags & 4) != 0 {
        return if running {
            "insane_move_runcrawl"
        } else {
            "insane_move_crawl"
        };
    }
    let normal = rand <= 0.5;
    if running {
        if normal {
            "insane_move_run_normal"
        } else {
            "insane_move_run_insane"
        }
    } else if normal {
        "insane_move_walk_normal"
    } else {
        "insane_move_walk_insane"
    }
}
/// Medic attack by patient state (`medic.ts` `attack`).
pub fn medic_attack_move_name(medic: bool) -> &'static str {
    if medic {
        "medic_move_attackCable"
    } else {
        "medic_move_attackBlaster"
    }
}
/// Tank attack strike (`tank.ts` `attack`): negative enemy health
/// strikes instead of choosing by range.
pub fn tank_counter_strike(enemy_health: f64) -> bool {
    enemy_health < 0.0
}
/// Jorg attack first move (`jorg.ts` `attack`).
pub fn jorg_attack_move_name(first: bool) -> &'static str {
    if first {
        "jorg_move_start_attack1"
    } else {
        "jorg_move_attack2"
    }
}
/// Jorg attack sound (`jorg.ts` `attack`).
pub fn jorg_attack_sound(first: bool) -> &'static str {
    if first {
        "boss3/bs3atck1.wav"
    } else {
        "boss3/bs3atck2.wav"
    }
}

/// One `stand` tick plan (`Definition.stand`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StandPlan {
    pub move_name: &'static str,
    /// Set `standGround` (insane cross stand).
    pub set_stand_ground: bool,
    /// Random stand frame for the actor's first second.
    pub frame: Option<i32>,
}
/// One `walk` tick plan (`Definition.walk`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WalkPlan {
    pub move_name: &'static str,
}
/// One `run` tick plan (`Definition.run`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RunPlan {
    pub move_name: &'static str,
    /// Tank brutal stamp (`enemy != null && isPlayer(enemy)`).
    pub set_brutal: Option<bool>,
}
/// One `attack` tick plan (`Definition.attack`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackPlan {
    pub move_name: Option<&'static str>,
    pub sound: Option<&'static str>,
    /// Attack sound loop to start (jorg `w_loop.wav`).
    pub loop_sound: Option<&'static str>,
    /// Pause deadline offset in seconds (actor attack).
    pub pause_seconds: Option<f64>,
    /// Tank rocket-arm pain stamp in seconds.
    pub pain_stamp_seconds: Option<f64>,
    /// Gladiator blind-fire target (`enemyEye`).
    pub blind_fire: bool,
    /// Tank brutal clear on counter-strike.
    pub clear_brutal: bool,
}
/// One `pain` tick plan (`Definition.pain`). `move_name` keeps the
/// current move when `None`; `sound` is `None` when the closure plays
/// no sound (actor, or a skill-3 swallow before the sound line).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PainPlan {
    pub move_name: Option<&'static str>,
    pub sound: Option<&'static str>,
    /// Whether the tick stamps `painTime = now + 3`.
    pub update_pain_time: bool,
    /// Skin stamp (`entity.skin |= 1` / `damagedSkin`).
    pub skin: bool,
}
/// One `die` tick plan (`Definition.die`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiePlan {
    pub move_name: Option<&'static str>,
    pub sound: Option<&'static str>,
    /// Gib through `standardGib`/custom gibs instead of the death move.
    pub gib: bool,
    /// Explode and remove (floater/flyer).
    pub explode: bool,
    /// `canTakeDamage` traits stamp.
    pub can_take_damage: Option<bool>,
    /// Zero `entity.count` (boss2/jorg/supertank).
    pub zero_count: bool,
    /// Stop the attack loop (jorg/makron).
    pub stop_loop: bool,
    /// Skin stamp (`entity.skin = 1`, mutant die).
    pub skin: bool,
}
/// One `sight` tick plan (`Definition.sight`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SightPlan {
    Sound(&'static str),
    Move(&'static str),
    None,
}
/// `stand` plan for one species tick.
pub fn stand_plan(
    classname: &str,
    kind: &str,
    spawnflags: i32,
    rand: f64,
    now: f64,
) -> StandPlan {
    let move_name = match kind {
        "floater" => {
            if floater_stand_first(rand) {
                "floater_move_stand1"
            } else {
                "floater_move_stand2"
            }
        }
        "insane" => insane_stand_move(spawnflags, rand),
        "actor" => "actor_move_stand",
        _ => match kind {
            "berserk" => "berserk_move_stand",
            "brain" => "brain_move_stand",
            "chick" => "chick_move_stand",
            "flipper" => "flipper_move_stand",
            "flyer" => "flyer_move_stand",
            "gladiator" => "gladiator_move_stand",
            "gunner" => "gunner_move_stand",
            "hover" => "hover_move_stand",
            "medic" => "medic_move_stand",
            "mutant" => "mutant_move_stand",
            "parasite" => "parasite_move_stand",
            "supertank" => "supertank_move_stand",
            "tank" => "tank_move_stand",
            "boss2" => "boss2_move_stand",
            "jorg" => "jorg_move_stand",
            "makron" => "makron_move_stand",
            _ => {
                let _ = classname;
                "infantry_move_stand"
            }
        },
    };
    let _ = now;
    StandPlan {
        move_name,
        set_stand_ground: kind == "insane" && (spawnflags & 8) != 0,
        frame: if kind == "actor" && now < 1.0 {
            Some(actor_stand_frame(rand, ACTOR_STAND101, ACTOR_STAND140))
        } else {
            None
        },
    }
}
/// `walk` plan for one species tick.
pub fn walk_plan(classname: &str, kind: &str, spawnflags: i32, frame: i32, rand: f64) -> WalkPlan {
    let move_name = match kind {
        "berserk" => "berserk_move_walk",
        "brain" => "brain_move_walk1",
        "chick" => "chick_move_walk",
        "flipper" => "flipper_move_walk",
        "floater" => "floater_move_walk",
        "flyer" => "flyer_move_walk",
        "gladiator" => "gladiator_move_walk",
        "gunner" => "gunner_move_walk",
        "hover" => "hover_move_walk",
        "medic" => "medic_move_walk",
        "mutant" => "mutant_move_start_walk",
        "parasite" => "parasite_move_start_walk",
        "supertank" => "supertank_move_forward",
        "tank" => "tank_move_walk",
        "boss2" => "boss2_move_walk",
        "jorg" => "jorg_move_walk",
        "makron" => "makron_move_walk",
        "actor" => "actor_move_walk",
        "insane" => insane_walk_move(spawnflags, frame, false, rand),
        _ => {
            let _ = classname;
            "infantry_move_walk"
        }
    };
    WalkPlan { move_name }
}
/// `run` plan for one species tick.
#[allow(clippy::too_many_arguments)]
pub fn run_plan(
    classname: &str,
    kind: &str,
    stand_ground: bool,
    current_move: &str,
    now: f64,
    pain_time: f64,
    has_enemy: bool,
    has_move_target: bool,
    enemy_is_player: bool,
    spawnflags: i32,
    frame: i32,
    rand: f64,
) -> RunPlan {
    let move_name = match kind {
        "berserk" => {
            if stand_ground {
                "berserk_move_stand"
            } else {
                "berserk_move_run1"
            }
        }
        "brain" => {
            if stand_ground {
                "brain_move_stand"
            } else {
                "brain_move_run"
            }
        }
        "chick" => chick_run_move(stand_ground, current_move),
        "flipper" => "flipper_move_start_run",
        "floater" => {
            if stand_ground {
                "floater_move_stand1"
            } else {
                "floater_move_run"
            }
        }
        "flyer" => {
            if stand_ground {
                "flyer_move_stand"
            } else {
                "flyer_move_run"
            }
        }
        "gladiator" => {
            if stand_ground {
                "gladiator_move_stand"
            } else {
                "gladiator_move_run"
            }
        }
        "gunner" => {
            if stand_ground {
                "gunner_move_stand"
            } else {
                "gunner_move_run"
            }
        }
        "hover" => {
            if stand_ground {
                "hover_move_stand"
            } else {
                "hover_move_run"
            }
        }
        "medic" => {
            if stand_ground {
                "medic_move_stand"
            } else {
                "medic_move_run"
            }
        }
        "mutant" => {
            if stand_ground {
                "mutant_move_stand"
            } else {
                "mutant_move_run"
            }
        }
        "parasite" => {
            if stand_ground {
                "parasite_move_stand"
            } else {
                "parasite_move_start_run"
            }
        }
        "supertank" => {
            if stand_ground {
                "supertank_move_stand"
            } else {
                "supertank_move_run"
            }
        }
        "tank" => tank_run_move(stand_ground, current_move),
        "boss2" => {
            if stand_ground {
                "boss2_move_stand"
            } else {
                "boss2_move_run"
            }
        }
        "jorg" => {
            if stand_ground {
                "jorg_move_stand"
            } else {
                "jorg_move_run"
            }
        }
        "makron" => {
            if stand_ground {
                "makron_move_stand"
            } else {
                "makron_move_run"
            }
        }
        "actor" => actor_run_move(now, pain_time, has_enemy, has_move_target, stand_ground),
        "insane" => insane_walk_move(spawnflags, frame, true, rand),
        _ => {
            let _ = classname;
            "infantry_move_run"
        }
    };
    let _ = enemy_is_player;
    RunPlan {
        move_name,
        set_brutal: if kind == "tank" {
            Some(has_enemy && enemy_is_player)
        } else {
            None
        },
    }
}

/// `attack` plan for one species tick. `melee` selects the `Definition.melee`
/// closure where distinct (`chick`/`floater`/`flyer`/`gladiator`/`mutant`).
#[allow(clippy::too_many_arguments)]
pub fn attack_plan(
    classname: &str,
    kind: &str,
    melee: bool,
    distance: f64,
    rand: f64,
    medic: bool,
    enemy_health: f64,
    spawnflags: i32,
) -> AttackPlan {
    let mut plan = AttackPlan {
        move_name: None,
        sound: None,
        loop_sound: None,
        pause_seconds: None,
        pain_stamp_seconds: None,
        blind_fire: false,
        clear_brutal: false,
    };
    match kind {
        "berserk" => {
            plan.move_name = Some(if berserk_melee_spike(rand) {
                "berserk_move_attack_spike"
            } else {
                "berserk_move_attack_club"
            });
        }
        "brain" => {
            plan.move_name = Some(if brain_melee_attack1(rand) {
                "brain_move_attack1"
            } else {
                "brain_move_attack2"
            });
        }
        "chick" => {
            plan.move_name = Some(if melee {
                "chick_move_start_slash"
            } else {
                "chick_move_start_attack1"
            });
        }
        "flipper" => {
            plan.move_name = Some("flipper_move_attack");
        }
        "floater" => {
            if melee {
                plan.move_name = Some(if floater_melee_attack3(rand) {
                    "floater_move_attack3"
                } else {
                    "floater_move_attack2"
                });
            } else {
                plan.move_name = Some("floater_move_attack1");
            }
        }
        "flyer" => {
            plan.move_name = Some(if melee {
                "flyer_move_start_melee"
            } else {
                "flyer_move_attack2"
            });
        }
        "gladiator" => {
            if melee {
                plan.move_name = Some("gladiator_move_attack_melee");
            } else if gladiator_rail(distance) {
                plan.move_name = Some("gladiator_move_attack_gun");
                plan.sound = Some("gladiator/railgun.wav");
                plan.blind_fire = true;
            } else {
                plan.move_name = Some("gladiator_move_attack_melee");
            }
        }
        "gunner" => {
            plan.move_name = Some(if gunner_attack_grenade(distance, rand) {
                "gunner_move_attack_grenade"
            } else {
                "gunner_move_attack_chain"
            });
        }
        "hover" => {
            plan.move_name = Some("hover_move_start_attack");
        }
        "medic" => {
            plan.move_name = Some(medic_attack_move_name(medic));
        }
        "mutant" => {
            plan.move_name = Some(if melee {
                "mutant_move_attack"
            } else {
                "mutant_move_jump"
            });
        }
        "parasite" => {
            plan.move_name = Some("parasite_move_drain");
        }
        "supertank" => {
            plan.move_name = Some(if supertank_attack_first(distance, rand) {
                "supertank_move_attack1"
            } else {
                "supertank_move_attack2"
            });
        }
        "tank" => {
            if tank_counter_strike(enemy_health) {
                plan.move_name = Some("tank_move_attack_strike");
                plan.clear_brutal = true;
            } else {
                let name = tank_attack_move(distance, rand);
                plan.move_name = Some(name);
                if name == "tank_move_attack_pre_rocket" {
                    plan.pain_stamp_seconds = Some(5.0);
                }
            }
        }
        "boss2" => {
            plan.move_name = Some(if crate::q2_monster_ai::boss2_attack_mg(distance, rand) {
                "boss2_move_attack_pre_mg"
            } else {
                "boss2_move_attack_rocket"
            });
        }
        "jorg" => {
            let first = jorg_attack_first(rand);
            plan.move_name = Some(jorg_attack_move_name(first));
            plan.sound = Some(jorg_attack_sound(first));
            if first {
                plan.loop_sound = Some("boss3/w_loop.wav");
            }
        }
        "makron" => {
            plan.move_name = Some(crate::q2_monster_ai::makron_attack_move(rand));
        }
        "actor" => {
            plan.move_name = Some("actor_move_attack");
            plan.pause_seconds = Some(((rand * 16.0).floor() + 10.0) * 0.1);
        }
        "insane" => {
            plan.move_name = Some(insane_stand_move(spawnflags, rand));
        }
        _ => {
            let _ = classname;
        }
    }
    plan
}

/// Exact `pain` sound for one tick (tiered per closure).
pub fn pain_sound_decision(classname: &str, kind: &str, damage: f64, rand: f64, health: f64) -> Option<&'static str> {
    let _ = classname;
    match kind {
        "berserk" => Some("berserk/berpain2.wav"),
        "boss2" => Some(if damage < 10.0 {
            "bosshovr/bhvpain3.wav"
        } else if damage < 30.0 {
            "bosshovr/bhvpain1.wav"
        } else {
            "bosshovr/bhvpain2.wav"
        }),
        "brain" => {
            let r = rand;
            Some(if r < 0.33 || r >= 0.66 {
                "brain/brnpain1.wav"
            } else {
                "brain/brnpain2.wav"
            })
        }
        "chick" => {
            let r = rand;
            Some(if r < 0.33 {
                "chick/chkpain1.wav"
            } else if r < 0.66 {
                "chick/chkpain2.wav"
            } else {
                "chick/chkpain3.wav"
            })
        }
        "flipper" => Some(if flipper_pain_first(rand) {
            "flipper/flppain1.wav"
        } else {
            "flipper/flppain2.wav"
        }),
        "floater" => Some(if floater_pain_first(rand) {
            "floater/fltpain1.wav"
        } else {
            "floater/fltpain2.wav"
        }),
        "flyer" => {
            let n = (rand * 3.0).floor() as i32;
            Some(if n == 1 {
                "flyer/flypain2.wav"
            } else {
                "flyer/flypain1.wav"
            })
        }
        "gladiator" => Some(if rand < 0.5 {
            "gladiator/pain.wav"
        } else {
            "gladiator/gldpain2.wav"
        }),
        "gunner" => Some(if rand < 0.5 {
            "gunner/gunpain2.wav"
        } else {
            "gunner/gunpain1.wav"
        }),
        "hover" => {
            let light = hover_light(damage);
            let first = hover_pain_first(light, rand);
            Some(if first {
                "hover/hovpain1.wav"
            } else {
                "hover/hovpain2.wav"
            })
        }
        "insane" => {
            let variant = 1 + ((rand * 2.0).floor() as i32);
            let band = crate::q2_monster_ai::insane_pain_band(health);
            Some(match (band, variant) {
                (25, 1) => "player/male/pain25_1.wav",
                (25, _) => "player/male/pain25_2.wav",
                (50, 1) => "player/male/pain50_1.wav",
                (50, _) => "player/male/pain50_2.wav",
                (75, 1) => "player/male/pain75_1.wav",
                (75, _) => "player/male/pain75_2.wav",
                (_, 1) => "player/male/pain100_1.wav",
                _ => "player/male/pain100_2.wav",
            })
        }
        "jorg" => Some(if damage <= 50.0 {
            "boss3/bs3pain1.wav"
        } else if damage <= 100.0 {
            "boss3/bs3pain2.wav"
        } else {
            "boss3/bs3pain3.wav"
        }),
        "makron" => Some(if damage <= 40.0 {
            "makron/pain3.wav"
        } else if damage <= 110.0 {
            "makron/pain2.wav"
        } else {
            "makron/pain1.wav"
        }),
        "medic" => Some(if rand < 0.5 {
            "medic/medpain1.wav"
        } else {
            "medic/medpain2.wav"
        }),
        "mutant" => {
            let r = rand;
            Some(if r < 0.33 || r >= 0.66 {
                "mutant/mutpain1.wav"
            } else {
                "mutant/mutpain2.wav"
            })
        }
        "parasite" => Some(if rand < 0.5 {
            "parasite/parpain1.wav"
        } else {
            "parasite/parpain2.wav"
        }),
        "supertank" => Some(if damage <= 10.0 {
            "bosstank/btkpain1.wav"
        } else if damage <= 25.0 {
            "bosstank/btkpain3.wav"
        } else {
            "bosstank/btkpain2.wav"
        }),
        "tank" => Some("tank/tnkpain2.wav"),
        "actor" => None,
        _ => None,
    }
}

/// Exact `die` sound for one tick.
pub fn death_sound_decision(kind: &str, rand: f64) -> Option<&'static str> {
    match kind {
        "berserk" => Some("berserk/berdeth2.wav"),
        "boss2" => Some("bosshovr/bhvdeth1.wav"),
        "brain" => Some("brain/brndeth1.wav"),
        "chick" => Some(if rand < 0.5 {
            "chick/chkdeth1.wav"
        } else {
            "chick/chkdeth2.wav"
        }),
        "flipper" => Some("flipper/flpdeth1.wav"),
        "floater" => Some("floater/fltdeth1.wav"),
        "flyer" => Some("flyer/flydeth1.wav"),
        "gladiator" => Some("gladiator/gldeth2.wav"),
        "gunner" => Some("gunner/death1.wav"),
        "hover" => Some(if rand < 0.5 {
            "hover/hovdeth1.wav"
        } else {
            "hover/hovdeth2.wav"
        }),
        "insane" => Some(match 1 + ((rand * 4.0).floor() as i32) {
            1 => "player/male/death1.wav",
            2 => "player/male/death2.wav",
            3 => "player/male/death3.wav",
            _ => "player/male/death4.wav",
        }),
        "jorg" => Some("boss3/bs3deth1.wav"),
        "makron" => Some("makron/death.wav"),
        "medic" => Some("medic/meddeth1.wav"),
        "mutant" => Some("mutant/mutdeth1.wav"),
        "parasite" => Some("parasite/pardeth1.wav"),
        "supertank" => Some("bosstank/btkdeth1.wav"),
        "tank" => Some("tank/death.wav"),
        "actor" => None,
        _ => None,
    }
}
/// `sight` plan for one species (`Definition.sight`).
pub fn sight_plan(classname: &str, kind: &str) -> SightPlan {
    if kind == "makron" {
        return SightPlan::Move("makron_move_sight");
    }
    match species_sight(classname) {
        Some(sound) => SightPlan::Sound(sound),
        None => SightPlan::None,
    }
}

/// `pain` plan for one species tick. Assumes the caller already synced
/// health; `now < pain_time` keeps the move and stamps nothing. `rand`
/// is the first host draw, `rand2` the second (makron pain6 double
/// roll, jorg frame bands). `skill == 3` swallows the move per species
/// (sound plays only when the closure emits it before the skill line).
#[allow(clippy::too_many_arguments)]
pub fn pain_plan(
    classname: &str,
    kind: &str,
    damage: f64,
    rand: f64,
    rand2: f64,
    health: f64,
    max_health: f64,
    now: f64,
    pain_time: f64,
    skill: i32,
    frame: i32,
    velocity_z: f64,
    spawnflags: i32,
) -> PainPlan {
    let skin = damaged_skin(health, max_health);
    if now < pain_time {
        return PainPlan {
            move_name: None,
            sound: None,
            update_pain_time: false,
            skin,
        };
    }
    let update = true;
    match kind {
        "berserk" => {
            let sound = pain_sound_decision(classname, kind, damage, rand, health);
            if skill == 3 {
                return PainPlan { move_name: None, sound, update_pain_time: update, skin };
            }
            PainPlan {
                move_name: Some(if berserk_pain(damage, rand) {
                    "berserk_move_pain2"
                } else {
                    "berserk_move_pain1"
                }),
                sound,
                update_pain_time: update,
                skin,
            }
        }
        "boss2" => PainPlan {
            move_name: Some(crate::q2_monster_ai::boss2_pain_move(damage)),
            sound: pain_sound_decision(classname, kind, damage, rand, health),
            update_pain_time: update,
            skin,
        },
        "brain" => {
            let sound = pain_sound_decision(classname, kind, damage, rand, health);
            if skill == 3 {
                return PainPlan { move_name: None, sound, update_pain_time: update, skin };
            }
            PainPlan {
                move_name: Some(match brain_pain_tier(rand) {
                    1 => "brain_move_pain1",
                    2 => "brain_move_pain2",
                    _ => "brain_move_pain3",
                }),
                sound,
                update_pain_time: update,
                skin,
            }
        }
        "chick" => {
            let sound = pain_sound_decision(classname, kind, damage, rand, health);
            if skill == 3 {
                return PainPlan { move_name: None, sound, update_pain_time: update, skin };
            }
            PainPlan {
                move_name: Some(match chick_pain(damage) {
                    1 => "chick_move_pain1",
                    2 => "chick_move_pain2",
                    _ => "chick_move_pain3",
                }),
                sound,
                update_pain_time: update,
                skin,
            }
        }
        "flipper" => {
            if skill == 3 {
                return PainPlan { move_name: None, sound: None, update_pain_time: update, skin };
            }
            let first = flipper_pain_first(rand);
            PainPlan {
                move_name: Some(if first {
                    "flipper_move_pain1"
                } else {
                    "flipper_move_pain2"
                }),
                sound: pain_sound_decision(classname, kind, damage, rand, health),
                update_pain_time: update,
                skin,
            }
        }
        "floater" => {
            if skill == 3 {
                return PainPlan { move_name: None, sound: None, update_pain_time: update, skin };
            }
            let first = floater_pain_first(rand);
            PainPlan {
                move_name: Some(if first {
                    "floater_move_pain1"
                } else {
                    "floater_move_pain2"
                }),
                sound: pain_sound_decision(classname, kind, damage, rand, health),
                update_pain_time: update,
                skin,
            }
        }
        "flyer" => {
            if skill == 3 {
                return PainPlan { move_name: None, sound: None, update_pain_time: update, skin };
            }
            PainPlan {
                move_name: Some(match flyer_pain_tier(rand) {
                    1 => "flyer_move_pain1",
                    2 => "flyer_move_pain2",
                    _ => "flyer_move_pain3",
                }),
                sound: pain_sound_decision(classname, kind, damage, rand, health),
                update_pain_time: update,
                skin,
            }
        }
        "gladiator" => {
            let sound = pain_sound_decision(classname, kind, damage, rand, health);
            if skill == 3 {
                return PainPlan { move_name: None, sound, update_pain_time: update, skin };
            }
            let airborne = gladiator_pain_air(velocity_z);
            PainPlan {
                move_name: Some(if airborne {
                    "gladiator_move_pain_air"
                } else {
                    "gladiator_move_pain"
                }),
                sound,
                update_pain_time: update,
                skin,
            }
        }
        "gunner" => {
            let sound = pain_sound_decision(classname, kind, damage, rand, health);
            if skill == 3 {
                return PainPlan { move_name: None, sound, update_pain_time: update, skin };
            }
            PainPlan {
                move_name: Some(match gunner_pain(damage) {
                    3 => "gunner_move_pain3",
                    2 => "gunner_move_pain2",
                    _ => "gunner_move_pain1",
                }),
                sound,
                update_pain_time: update,
                skin,
            }
        }
        "hover" => {
            if skill == 3 {
                return PainPlan { move_name: None, sound: None, update_pain_time: update, skin };
            }
            let light = hover_light(damage);
            let first = hover_pain_first(light, rand);
            PainPlan {
                move_name: Some(crate::q2_monster_ai::hover_pain_move(light, first)),
                sound: pain_sound_decision(classname, kind, damage, rand, health),
                update_pain_time: update,
                skin,
            }
        }
        "insane" => {
            let sound = pain_sound_decision(classname, kind, damage, rand, health);
            if skill == 3 {
                return PainPlan { move_name: None, sound, update_pain_time: update, skin: false };
            }
            PainPlan {
                move_name: Some(insane_pain_move(
                    (spawnflags & 8) != 0,
                    insane_is_crawling(frame),
                )),
                sound,
                update_pain_time: update,
                skin: false,
            }
        }
        "jorg" => {
            if jorg_pain_small_blocked(damage, rand) {
                return PainPlan { move_name: None, sound: None, update_pain_time: false, skin };
            }
            if jorg_pain_frame_blocked(
                frame,
                rand,
                JORG_ATTAK101,
                JORG_ATTAK108,
                JORG_ATTAK109,
                JORG_ATTAK114,
                JORG_ATTAK201,
                JORG_ATTAK208,
            ) {
                // The band rolls consume `rand`; the band check above
                // already probed with `rand`. TS rolls separately per
                // band; one draw keeps parity with the kernel tests.
                let _ = rand2;
                return PainPlan { move_name: None, sound: None, update_pain_time: false, skin };
            }
            if skill == 3 {
                return PainPlan { move_name: None, sound: None, update_pain_time: update, skin };
            }
            if jorg_pain_big_blocked(damage, rand2) {
                return PainPlan { move_name: None, sound: None, update_pain_time: update, skin };
            }
            PainPlan {
                move_name: Some(crate::q2_monster_ai::jorg_pain_move(damage)),
                sound: pain_sound_decision(classname, kind, damage, rand, health),
                update_pain_time: update,
                skin,
            }
        }
        "makron" => {
            if makron_pain_small_blocked(damage, rand) {
                return PainPlan { move_name: None, sound: None, update_pain_time: false, skin };
            }
            if skill == 3 {
                return PainPlan { move_name: None, sound: None, update_pain_time: update, skin };
            }
            if makron_pain6_blocked(damage, rand, rand2) && damage > 110.0 {
                return PainPlan { move_name: None, sound: None, update_pain_time: update, skin };
            }
            PainPlan {
                move_name: crate::q2_monster_ai::makron_pain_move(damage),
                sound: pain_sound_decision(classname, kind, damage, rand, health),
                update_pain_time: update,
                skin,
            }
        }
        "medic" => {
            if skill == 3 {
                return PainPlan { move_name: None, sound: None, update_pain_time: update, skin };
            }
            PainPlan {
                move_name: Some(if medic_pain_first(rand) {
                    "medic_move_pain1"
                } else {
                    "medic_move_pain2"
                }),
                sound: pain_sound_decision(classname, kind, damage, rand, health),
                update_pain_time: update,
                skin,
            }
        }
        "mutant" => {
            if skill == 3 {
                return PainPlan { move_name: None, sound: None, update_pain_time: update, skin };
            }
            PainPlan {
                move_name: Some(match mutant_pain_tier(rand) {
                    1 => "mutant_move_pain1",
                    2 => "mutant_move_pain2",
                    _ => "mutant_move_pain3",
                }),
                sound: pain_sound_decision(classname, kind, damage, rand, health),
                update_pain_time: update,
                skin,
            }
        }
        "parasite" => {
            if skill == 3 {
                return PainPlan { move_name: None, sound: None, update_pain_time: update, skin };
            }
            PainPlan {
                move_name: Some("parasite_move_pain1"),
                sound: pain_sound_decision(classname, kind, damage, rand, health),
                update_pain_time: update,
                skin,
            }
        }
        "supertank" => {
            if supertank_pain_blocked(damage, rand) {
                return PainPlan { move_name: None, sound: None, update_pain_time: false, skin };
            }
            if supertank_pain_frame_blocked(skill, frame, SUPERTANK_ATTAK2_1, SUPERTANK_ATTAK2_14) {
                return PainPlan { move_name: None, sound: None, update_pain_time: false, skin };
            }
            if skill == 3 {
                return PainPlan { move_name: None, sound: None, update_pain_time: update, skin };
            }
            PainPlan {
                move_name: Some(crate::q2_monster_ai::supertank_pain_move(damage)),
                sound: pain_sound_decision(classname, kind, damage, rand, health),
                update_pain_time: update,
                skin,
            }
        }
        "tank" => {
            if tank_pain_blocked(damage, rand) {
                return PainPlan { move_name: None, sound: None, update_pain_time: false, skin };
            }
            if tank_pain_frame_blocked(
                skill,
                frame,
                TANK_ATTAK301,
                TANK_ATTAK330,
                TANK_ATTAK101,
                TANK_ATTAK116,
            ) {
                return PainPlan { move_name: None, sound: None, update_pain_time: false, skin };
            }
            let sound = pain_sound_decision(classname, kind, damage, rand, health);
            if skill == 3 {
                return PainPlan { move_name: None, sound, update_pain_time: update, skin };
            }
            PainPlan {
                move_name: Some(crate::q2_monster_ai::tank_pain_move(damage)),
                sound,
                update_pain_time: update,
                skin,
            }
        }
        "actor" => {
            // `actor.ts` pain: no pain sound (taunt prints are attacker
            // headed); the move tier is the only visible effect here.
            let n = (rand * 3.0).floor() as i32;
            PainPlan {
                move_name: Some(match n {
                    0 => "actor_move_pain1",
                    1 => "actor_move_pain2",
                    _ => "actor_move_pain3",
                }),
                sound: None,
                update_pain_time: update,
                skin,
            }
        }
        _ => {
            let _ = classname;
            PainPlan { move_name: None, sound: None, update_pain_time: false, skin: false }
        }
    }
}

/// `die` plan for one species tick. `health <= gib_health` gibs only
/// for the `standardGib`/`beginDeath` species; boss2/jorg/supertank
/// die unconditionally and floater/flyer explode unconditionally.
pub fn die_plan(classname: &str, kind: &str, health: f64, gib_health: f64, damage: f64, rand: f64, frame: i32, spawnflags: i32) -> DiePlan {
    let should_gib = health <= gib_health;
    match kind {
        "floater" | "flyer" => DiePlan {
            move_name: None,
            sound: death_sound_decision(kind, rand),
            gib: false,
            explode: true,
            can_take_damage: None,
            zero_count: false,
            stop_loop: false,
            skin: false,
        },
        "boss2" => DiePlan {
            move_name: Some("boss2_move_death"),
            sound: death_sound_decision(kind, rand),
            gib: false,
            explode: false,
            can_take_damage: Some(false),
            zero_count: true,
            stop_loop: false,
            skin: false,
        },
        "jorg" => DiePlan {
            move_name: Some("jorg_move_death"),
            sound: death_sound_decision(kind, rand),
            gib: false,
            explode: false,
            can_take_damage: Some(false),
            zero_count: true,
            stop_loop: true,
            skin: false,
        },
        "makron" => {
            if should_gib {
                DiePlan {
                    move_name: None,
                    sound: Some("misc/udeath.wav"),
                    gib: true,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: true,
                    skin: false,
                }
            } else {
                DiePlan {
                    move_name: Some("makron_move_death2"),
                    sound: death_sound_decision(kind, rand),
                    gib: false,
                    explode: false,
                    can_take_damage: Some(true),
                    zero_count: false,
                    stop_loop: true,
                    skin: false,
                }
            }
        }
        "supertank" => DiePlan {
            move_name: Some("supertank_move_death"),
            sound: death_sound_decision(kind, rand),
            gib: false,
            explode: false,
            can_take_damage: Some(false),
            zero_count: true,
            stop_loop: false,
            skin: false,
        },
        "tank" => {
            if should_gib {
                DiePlan {
                    move_name: None,
                    sound: Some("misc/udeath.wav"),
                    gib: true,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                }
            } else {
                DiePlan {
                    move_name: Some("tank_move_death"),
                    sound: death_sound_decision(kind, rand),
                    gib: false,
                    explode: false,
                    can_take_damage: Some(true),
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                }
            }
        }
        "insane" => {
            if should_gib {
                DiePlan {
                    move_name: None,
                    sound: Some("misc/udeath.wav"),
                    gib: true,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                }
            } else if (spawnflags & 8) != 0 {
                DiePlan {
                    move_name: None,
                    sound: death_sound_decision(kind, rand),
                    gib: false,
                    explode: false,
                    can_take_damage: Some(true),
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                }
            } else {
                DiePlan {
                    move_name: Some(if insane_is_crawling(frame) {
                        "insane_move_crawl_death"
                    } else {
                        "insane_move_stand_death"
                    }),
                    sound: death_sound_decision(kind, rand),
                    gib: false,
                    explode: false,
                    can_take_damage: Some(true),
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                }
            }
        }
        "berserk" => DiePlan {
            move_name: Some(if berserk_death1_move(damage) {
                "berserk_move_death1"
            } else {
                "berserk_move_death2"
            }),
            sound: if should_gib {
                Some("misc/udeath.wav")
            } else {
                death_sound_decision(kind, rand)
            },
            gib: should_gib,
            explode: false,
            can_take_damage: if should_gib { None } else { Some(true) },
            zero_count: false,
            stop_loop: false,
            skin: false,
        },
        "brain" => DiePlan {
            move_name: Some(if brain_death_first(rand) {
                "brain_move_death1"
            } else {
                "brain_move_death2"
            }),
            sound: if should_gib {
                Some("misc/udeath.wav")
            } else {
                death_sound_decision(kind, rand)
            },
            gib: should_gib,
            explode: false,
            can_take_damage: if should_gib { None } else { Some(true) },
            zero_count: false,
            stop_loop: false,
            skin: false,
        },
        "chick" => DiePlan {
            move_name: Some(if rand < 0.5 {
                "chick_move_death1"
            } else {
                "chick_move_death2"
            }),
            sound: if should_gib {
                Some("misc/udeath.wav")
            } else {
                death_sound_decision(kind, rand)
            },
            gib: should_gib,
            explode: false,
            can_take_damage: if should_gib { None } else { Some(true) },
            zero_count: false,
            stop_loop: false,
            skin: false,
        },
        "flipper" => DiePlan {
            move_name: Some("flipper_move_death"),
            sound: if should_gib {
                Some("misc/udeath.wav")
            } else {
                death_sound_decision(kind, rand)
            },
            gib: should_gib,
            explode: false,
            can_take_damage: if should_gib { None } else { Some(true) },
            zero_count: false,
            stop_loop: false,
            skin: false,
        },
        "gladiator" => DiePlan {
            move_name: Some("gladiator_move_death"),
            sound: if should_gib {
                Some("misc/udeath.wav")
            } else {
                death_sound_decision(kind, rand)
            },
            gib: should_gib,
            explode: false,
            can_take_damage: if should_gib { None } else { Some(true) },
            zero_count: false,
            stop_loop: false,
            skin: false,
        },
        "gunner" => DiePlan {
            move_name: Some("gunner_move_death"),
            sound: if should_gib {
                Some("misc/udeath.wav")
            } else {
                death_sound_decision(kind, rand)
            },
            gib: should_gib,
            explode: false,
            can_take_damage: if should_gib { None } else { Some(true) },
            zero_count: false,
            stop_loop: false,
            skin: false,
        },
        "hover" => DiePlan {
            move_name: Some("hover_move_death1"),
            sound: if should_gib {
                Some("misc/udeath.wav")
            } else {
                death_sound_decision(kind, rand)
            },
            gib: should_gib,
            explode: false,
            can_take_damage: if should_gib { None } else { Some(true) },
            zero_count: false,
            stop_loop: false,
            skin: false,
        },
        "medic" => DiePlan {
            move_name: Some("medic_move_death"),
            sound: if should_gib {
                Some("misc/udeath.wav")
            } else {
                death_sound_decision(kind, rand)
            },
            gib: should_gib,
            explode: false,
            can_take_damage: if should_gib { None } else { Some(true) },
            zero_count: false,
            stop_loop: false,
            skin: false,
        },
        "mutant" => DiePlan {
            move_name: Some(if rand < 0.5 {
                "mutant_move_death1"
            } else {
                "mutant_move_death2"
            }),
            sound: if should_gib {
                Some("misc/udeath.wav")
            } else {
                death_sound_decision(kind, rand)
            },
            gib: should_gib,
            explode: false,
            can_take_damage: if should_gib { None } else { Some(true) },
            zero_count: false,
            stop_loop: false,
            skin: true,
        },
        "parasite" => DiePlan {
            move_name: Some("parasite_move_death"),
            sound: if should_gib {
                Some("misc/udeath.wav")
            } else {
                death_sound_decision(kind, rand)
            },
            gib: should_gib,
            explode: false,
            can_take_damage: if should_gib { None } else { Some(true) },
            zero_count: false,
            stop_loop: false,
            skin: false,
        },
        "actor" => {
            if should_gib {
                DiePlan {
                    move_name: None,
                    sound: Some("misc/udeath.wav"),
                    gib: true,
                    explode: false,
                    can_take_damage: None,
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                }
            } else {
                DiePlan {
                    move_name: Some(if rand < 0.5 {
                        "actor_move_death1"
                    } else {
                        "actor_move_death2"
                    }),
                    sound: None,
                    gib: false,
                    explode: false,
                    can_take_damage: Some(true),
                    zero_count: false,
                    stop_loop: false,
                    skin: false,
                }
            }
        }
        _ => {
            let _ = classname;
            DiePlan {
                move_name: None,
                sound: None,
                gib: false,
                explode: false,
                can_take_damage: None,
                zero_count: false,
                stop_loop: false,
                skin: false,
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Remaining Definition handler plans (W16-base-remainder): faithful pure
// ports of the `search`/`idle`/`dodge`/`checkAttack`/`initialize`
// closures (plus insane `afterSpawn`) in
// `content/q2/base/monsters/*.ts` and `bossCheckAttack` in
// `boss-common.ts`. Host effects (sounds, patient acquire, trace,
// inventory/screen, loop sounds) are returned as plans. The per-frame
// `callbacks` weapon/duck/fidget bodies stay host-bound.
// ---------------------------------------------------------------------------

/// One `search` tick plan (`Definition.search`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SearchPlan {
    pub sound: Option<&'static str>,
    /// Sound channel (`sound()` default 2).
    pub channel: i32,
    /// Sound attenuation (`sound()` default 1; boss2 0, medic 2).
    pub attenuation: i32,
    /// Medic patient acquire, `Some(preserve_enemy)` when attempted.
    pub medic_acquire_preserve: Option<bool>,
}
/// `search` plan for one species tick. Species without a `search`
/// closure (chick/flipper/floater/flyer/insane/makron/parasite/tank/
/// actor) plan nothing; the medic sounds and, only when it kept no old
/// enemy, acquires a patient preserving its enemy.
pub fn search_plan(classname: &str, kind: &str, rand: f64, has_old_enemy: bool) -> SearchPlan {
    let _ = classname;
    let mut plan = SearchPlan {
        sound: None,
        channel: SOUND_CHANNEL_DEFAULT,
        attenuation: SOUND_ATTENUATION_DEFAULT,
        medic_acquire_preserve: None,
    };
    match kind {
        "berserk" => plan.sound = Some("berserk/bersrch1.wav"),
        "brain" => plan.sound = Some("brain/brnsrch1.wav"),
        "boss2" => {
            plan.attenuation = 0;
            if rand < 0.5 {
                plan.sound = Some("bosshovr/bhvunqv1.wav");
            }
        }
        "gladiator" => plan.sound = Some("gladiator/gldsrch1.wav"),
        "gunner" => plan.sound = Some("gunner/gunsrch1.wav"),
        "hover" => {
            plan.sound = Some(if rand < 0.5 {
                "hover/hovsrch1.wav"
            } else {
                "hover/hovsrch2.wav"
            });
        }
        "jorg" => {
            plan.sound = Some(if rand <= 0.3 {
                "boss3/bs3srch1.wav"
            } else if rand <= 0.6 {
                "boss3/bs3srch2.wav"
            } else {
                "boss3/bs3srch3.wav"
            });
        }
        "medic" => {
            plan.sound = Some("medic/medsrch1.wav");
            plan.attenuation = 2;
            if !has_old_enemy {
                plan.medic_acquire_preserve = Some(true);
            }
        }
        "mutant" => plan.sound = Some("mutant/mutsrch1.wav"),
        "supertank" => {
            plan.sound = Some(if rand < 0.5 {
                "bosstank/btkunqv1.wav"
            } else {
                "bosstank/btkunqv2.wav"
            });
        }
        _ => {}
    }
    plan
}

/// One `idle` tick plan (`Definition.idle`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IdlePlan {
    pub sound: Option<&'static str>,
    /// Sound channel (brain idle uses 0, the rest 2).
    pub channel: i32,
    /// Sound attenuation (2 for every idle sound here).
    pub attenuation: i32,
    pub move_name: Option<&'static str>,
    /// Medic patient acquire, `Some(preserve_enemy)` when attempted.
    pub medic_acquire_preserve: Option<bool>,
}
/// `idle` plan for one species tick. Species without an `idle` closure
/// plan nothing (gunner's `gunner_idlesound` is a frame callback, not
/// `Definition.idle`); the medic always tries to acquire a patient
/// without preserving its enemy.
pub fn idle_plan(classname: &str, kind: &str) -> IdlePlan {
    let _ = classname;
    let mut plan = IdlePlan {
        sound: None,
        channel: SOUND_CHANNEL_DEFAULT,
        attenuation: 2,
        move_name: None,
        medic_acquire_preserve: None,
    };
    match kind {
        "brain" => {
            plan.sound = Some("brain/brnlens1.wav");
            plan.channel = 0;
            plan.move_name = Some("brain_move_idle");
        }
        "floater" => plan.sound = Some("floater/fltidle1.wav"),
        "flyer" => plan.sound = Some("flyer/flysrch1.wav"),
        "gladiator" => plan.sound = Some("gladiator/gldidle1.wav"),
        "medic" => {
            plan.sound = Some("medic/idle.wav");
            plan.medic_acquire_preserve = Some(false);
        }
        "mutant" => {
            plan.move_name = Some("mutant_move_idle");
            plan.sound = Some("mutant/mutidle1.wav");
        }
        "parasite" => plan.move_name = Some("parasite_move_start_fidget"),
        "tank" => plan.sound = Some("tank/tnkidle1.wav"),
        _ => plan.attenuation = SOUND_ATTENUATION_DEFAULT,
    }
    plan
}

/// One `dodge` tick plan (`Definition.dodge`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DodgePlan {
    pub move_name: Option<&'static str>,
    /// Brain duck hold deadline (`now + eta + 0.5`).
    pub pause_time: Option<f64>,
    /// Adopt the attacker as enemy when none is set (`enemy ??=`).
    pub adopt_attacker: bool,
}
/// `dodge` plan for one species tick (brain/chick/gunner/medic only):
/// `rand > 0.25` refuses; otherwise adopt the attacker if enemy-less
/// and enter the species duck move. The brain also holds its duck
/// until `now + eta + 0.5`.
pub fn dodge_plan(classname: &str, kind: &str, rand: f64, now: f64, eta: f64) -> DodgePlan {
    let _ = classname;
    let mut plan = DodgePlan {
        move_name: None,
        pause_time: None,
        adopt_attacker: false,
    };
    let move_name = match kind {
        "brain" => "brain_move_duck",
        "chick" => "chick_move_duck",
        "gunner" => "gunner_move_duck",
        "medic" => "medic_move_duck",
        _ => return plan,
    };
    if !brain_dodge(rand) {
        return plan;
    }
    plan.move_name = Some(move_name);
    plan.adopt_attacker = true;
    if kind == "brain" {
        plan.pause_time = Some(now + eta + 0.5);
    }
    plan
}

/// One `checkAttack` tick plan (`Definition.checkAttack` /
/// `bossCheckAttack`). `attack` is the TS boolean; `use_default`
/// defers to the foundation default perception check.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CheckAttackPlan {
    pub attack: bool,
    /// Attack-state stamp (`melee`/`missile`/`sliding`/`straight`).
    pub attack_state: Option<&'static str>,
    /// Ranged cooldown deadline stamp (`now + 2*rand` on a boss hit).
    pub attack_finished: Option<f64>,
    /// Move entered at once (medic cable-mode `attack()` call).
    pub move_name: Option<&'static str>,
    /// Defer to `defaultCheckAttack` (host perception).
    pub use_default: bool,
}
/// `bossCheckAttack` (`boss-common.ts`) for boss2/jorg/makron. The
/// host supplies the trace outcome (`trace_hits_enemy`/`fraction`
/// against `BOSS_ATTACK_MASK`) and the three random draws in TS order
/// (chance, missile delay, fly state); the `idealYaw` stamp on the
/// non-blocked path stays host-side. Melee inside 80 wins before the
/// ranged/cooldown/range gates.
#[allow(clippy::too_many_arguments)]
pub fn boss_check_attack_plan(
    hover: bool,
    allow_non_solid: bool,
    has_enemy: bool,
    enemy_alive: bool,
    trace_hits_enemy: bool,
    trace_fraction: f64,
    enemy_non_solid: bool,
    distance: f64,
    has_melee: bool,
    has_ranged: bool,
    now: f64,
    attack_finished: f64,
    stand_ground: bool,
    fly: bool,
    rand_chance: f64,
    rand_delay: f64,
    rand_fly: f64,
) -> CheckAttackPlan {
    let mut plan = CheckAttackPlan {
        attack: false,
        attack_state: None,
        attack_finished: None,
        move_name: None,
        use_default: false,
    };
    if !has_enemy {
        return plan;
    }
    if enemy_alive
        && !trace_hits_enemy
        && (!allow_non_solid || !enemy_non_solid || trace_fraction < 1.0)
    {
        return plan;
    }
    if boss_melee_gate(distance) {
        plan.attack = true;
        plan.attack_state = Some(if has_melee { "melee" } else { "missile" });
        return plan;
    }
    if !boss_ranged_gate(has_ranged, distance, now >= attack_finished) {
        return plan;
    }
    if rand_chance < boss_chance(stand_ground, hover, distance)
        || (allow_non_solid && enemy_non_solid)
    {
        plan.attack = true;
        plan.attack_state = Some("missile");
        plan.attack_finished = Some(boss_missile_delay(now, rand_delay));
        return plan;
    }
    if fly {
        plan.attack_state = Some(boss_fly_state(rand_fly));
    }
    plan
}
/// `checkAttack` plan for one species tick: boss2 (`hover = true`),
/// jorg and makron run `boss_check_attack_plan`, the mutant its
/// alive/melee/z-overlap/planar gate, and a cable-mode medic attacks
/// at once. Every other species (and a blaster medic) defers to the
/// default check. Mutant z inputs are world-space band edges
/// (`origin.z + bounds.min/max.z`, enemy minimum and size).
#[allow(clippy::too_many_arguments)]
pub fn check_attack_plan(
    classname: &str,
    kind: &str,
    medic: bool,
    enemy_alive: bool,
    has_enemy: bool,
    trace_hits_enemy: bool,
    trace_fraction: f64,
    distance: f64,
    has_melee: bool,
    has_ranged: bool,
    now: f64,
    attack_finished: f64,
    stand_ground: bool,
    fly: bool,
    rand: f64,
    rand_delay: f64,
    rand_fly: f64,
    body_min_z: f64,
    body_max_z: f64,
    enemy_min_z: f64,
    enemy_size_z: f64,
    horizontal: f64,
) -> CheckAttackPlan {
    let _ = classname;
    match kind {
        "boss2" | "jorg" | "makron" => boss_check_attack_plan(
            kind == "boss2",
            false,
            has_enemy,
            enemy_alive,
            trace_hits_enemy,
            trace_fraction,
            false,
            distance,
            has_melee,
            has_ranged,
            now,
            attack_finished,
            stand_ground,
            fly,
            rand,
            rand_delay,
            rand_fly,
        ),
        "medic" if medic => CheckAttackPlan {
            attack: true,
            attack_state: None,
            attack_finished: None,
            move_name: Some(medic_attack_move_name(true)),
            use_default: false,
        },
        "mutant" => {
            let mut plan = CheckAttackPlan {
                attack: false,
                attack_state: None,
                attack_finished: None,
                move_name: None,
                use_default: false,
            };
            if !enemy_alive {
                return plan;
            }
            match crate::q2_monster_ai::mutant_check_attack(
                distance,
                body_min_z,
                body_max_z,
                enemy_min_z,
                enemy_size_z,
                horizontal,
                rand,
            ) {
                crate::q2_monster_ai::MutantAttack::Melee => {
                    plan.attack = true;
                    plan.attack_state = Some("melee");
                }
                crate::q2_monster_ai::MutantAttack::Missile => {
                    plan.attack = true;
                    plan.attack_state = Some("missile");
                }
                crate::q2_monster_ai::MutantAttack::None => {}
            }
            plan
        }
        _ => CheckAttackPlan {
            attack: false,
            attack_state: None,
            attack_finished: None,
            move_name: None,
            use_default: true,
        },
    }
}

/// Brain power-screen cells and capacity (`brain.ts` `initialize`).
pub const BRAIN_POWER_CELLS: i32 = 100;
/// Medic patient search radius (`medic.ts` `patient`).
pub const MEDIC_PATIENT_RADIUS: f64 = 1024.0;
/// Insane cross bounds (`insane.ts` `initialize`, spawnflag 8).
pub const INSANE_CROSS_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, 0.0, 0.0], [16.0, 8.0, 32.0]);
/// Insane cross entity flags (`1 | 2048`, spawnflag 8).
pub const INSANE_CROSS_FLAGS: i32 = 1 | 2048;
/// Jorg secondary model (`jorg.ts` `initialize`).
pub const JORG_MODEL2: &str = "models/monsters/boss3/jorg/tris.md2";

/// One `initialize` tick plan (`Definition.initialize`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InitializePlan {
    /// Remove the entity (actor without target/targetname).
    pub remove: bool,
    /// `goodGuy` stamp (actor, insane).
    pub good_guy: bool,
    /// Spawn-health override (actor `health` field or 100).
    pub max_health: Option<f64>,
    /// `use` callback to bind (actor `actor_use`).
    pub use_callback: Option<&'static str>,
    /// `laserImmune` stamp (boss2).
    pub laser_immune: bool,
    /// Engine loop sound to start (boss2/floater/flyer/hover).
    pub loop_sound: Option<&'static str>,
    /// Power cells to configure (brain, capacity `BRAIN_POWER_CELLS`).
    pub power_cells: Option<i32>,
    /// Power screen on/off (brain on; `restore` only rebinds cells).
    pub screen: Option<bool>,
    /// Stand move entered at once (floater calls its `stand`).
    pub stand_move: Option<&'static str>,
    /// Move `target` into `targetname` (flyer on jail5 at z -104).
    pub swap_target_to_targetname: bool,
    /// `standGround` stamp (insane spawnflag 16).
    pub stand_ground: bool,
    /// Fly locomotion stamp (insane spawnflag 8).
    pub locomotion_fly: bool,
    /// Entity flags to OR in (insane spawnflag 8).
    pub flags_or: i32,
    /// Bounds override (insane spawnflag 8 cross bounds).
    pub bounds: Option<([f64; 3], [f64; 3])>,
    /// Secondary model (jorg).
    pub model2: Option<&'static str>,
    /// Skin stamp (tank commander 2).
    pub skin: Option<i32>,
}
/// `initialize` plan for one species spawn. `spawn_health` is the
/// actor's `health` spawn field (0 = absent, falling back to 100);
/// `rand` is the floater stand draw. Species without an `initialize`
/// closure plan nothing.
#[allow(clippy::too_many_arguments)]
pub fn initialize_plan(
    classname: &str,
    kind: &str,
    spawnflags: i32,
    rand: f64,
    map_name: &str,
    origin_z: f64,
    has_target: bool,
    has_targetname: bool,
    spawn_health: f64,
) -> InitializePlan {
    let mut plan = InitializePlan {
        remove: false,
        good_guy: false,
        max_health: None,
        use_callback: None,
        laser_immune: false,
        loop_sound: None,
        power_cells: None,
        screen: None,
        stand_move: None,
        swap_target_to_targetname: false,
        stand_ground: false,
        locomotion_fly: false,
        flags_or: 0,
        bounds: None,
        model2: None,
        skin: None,
    };
    if classname == "monster_tank_commander" {
        plan.skin = Some(2);
        return plan;
    }
    match kind {
        "actor" => {
            if !has_targetname || !has_target {
                plan.remove = true;
                return plan;
            }
            plan.good_guy = true;
            plan.max_health = Some(if spawn_health != 0.0 {
                spawn_health
            } else {
                100.0
            });
            plan.use_callback = Some("actor_use");
        }
        "boss2" => {
            plan.laser_immune = true;
            plan.loop_sound = Some("bosshovr/bhvengn1.wav");
        }
        "brain" => {
            plan.power_cells = Some(BRAIN_POWER_CELLS);
            plan.screen = Some(true);
        }
        "floater" => {
            plan.loop_sound = Some("floater/fltsrch1.wav");
            plan.stand_move = Some(if floater_stand_first(rand) {
                "floater_move_stand1"
            } else {
                "floater_move_stand2"
            });
        }
        "flyer" => {
            plan.swap_target_to_targetname =
                map_name.eq_ignore_ascii_case("jail5") && origin_z == -104.0;
            plan.loop_sound = Some("flyer/flyidle1.wav");
        }
        "hover" => plan.loop_sound = Some("hover/hovidle1.wav"),
        "insane" => {
            plan.good_guy = true;
            plan.stand_ground = (spawnflags & 16) != 0;
            if (spawnflags & 8) != 0 {
                plan.locomotion_fly = true;
                plan.flags_or = INSANE_CROSS_FLAGS;
                plan.bounds = Some(INSANE_CROSS_BOUNDS);
            }
        }
        "jorg" => plan.model2 = Some(JORG_MODEL2),
        _ => {}
    }
    plan
}
/// Insane `afterSpawn` skin: `floor(rand*3)` unless crossed (flag 8).
pub fn insane_after_spawn_skin(spawnflags: i32, rand: f64) -> Option<i32> {
    if (spawnflags & 8) != 0 {
        None
    } else {
        Some((rand * 3.0).floor() as i32)
    }
}




