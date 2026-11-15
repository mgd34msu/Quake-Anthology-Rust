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
        pain_sound: "flipper/flpain1.wav",
        death_sound: "flipper/fldeth1.wav",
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
        pain_sound: "gladiator/glpain1.wav",
        death_sound: "gladiator/gldeth1.wav",
    },
    SpeciesRow {
        classname: "monster_gunner",
        kind: "gunner",
        health: 175,
        gib_health: -70.0,
        mass: 200,
        sight: Some("gunner/sight1.wav"),
        pain_sound: "gunner/gnpain1.wav",
        death_sound: "gunner/gndeth1.wav",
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
        pain_sound: "supertank/stpain1.wav",
        death_sound: "supertank/stdeth1.wav",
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
        pain_sound: "boss2/b2pain1.wav",
        death_sound: "boss2/b2deth1.wav",
    },
    SpeciesRow {
        classname: "monster_jorg",
        kind: "jorg",
        health: 3000,
        gib_health: -2000.0,
        mass: 1000,
        sight: None,
        pain_sound: "jorg/jpain1.wav",
        death_sound: "jorg/jdeth1.wav",
    },
    SpeciesRow {
        classname: "monster_makron",
        kind: "makron",
        health: 3000,
        gib_health: -2000.0,
        mass: 500,
        sight: None,
        pain_sound: "makron/mpain1.wav",
        death_sound: "makron/mdeth1.wav",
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
        pain_sound: "insane/ipain1.wav",
        death_sound: "insane/ideth1.wav",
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
