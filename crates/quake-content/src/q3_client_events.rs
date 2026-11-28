// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client-events kernels. Pure core of
//! `src/content/q3/team-arena/client-events.ts`: the two-slot
//! predictable-event ring, fall damage, and holdable dispatch.

/// Event ring slots.
pub const EVENT_RING_SLOTS: usize = 2;
/// Fall damage: medium/far.
pub const FALL_DAMAGE_MEDIUM: i32 = 5;
pub const FALL_DAMAGE_FAR: i32 = 10;
/// Pain debounce after fall damage.
pub const FALL_PAIN_DEBOUNCE: i32 = 200;
/// Means of death for falls.
pub const MOD_FALLING: i32 = 19;
/// dmflags bit disabling fall damage.
pub const DMFLAG_NO_FALLING: i32 = 8;
/// Holdable heal amount.
pub const HOLDABLE_HEAL: i32 = 25;
/// Invulnerability duration.
pub const INVULNERABILITY_TIME: i32 = 10000;
/// Team numbers.
pub const TEAM_RED: i32 = 1;
pub const TEAM_BLUE: i32 = 2;
/// Harvester gametype.
pub const GT_HARVESTER: i32 = 7;

/// Oldest event sequence: sequence - 2, clamped to the incoming value.
/// Int32-wrapping like TS `|0` (`sequence - 2`).
pub fn oldest_event(sequence: i32, old: i32) -> i32 {
    let oldest = sequence.wrapping_sub(EVENT_RING_SLOTS as i32);
    if old < oldest {
        oldest
    } else {
        old
    }
}

/// Ring slot for an event sequence index.
pub fn event_slot(sequence: i32) -> usize {
    (sequence & 1) as usize
}

/// Fall damage for far vs medium.
pub fn fall_damage(far: bool) -> i32 {
    if far {
        FALL_DAMAGE_FAR
    } else {
        FALL_DAMAGE_MEDIUM
    }
}

/// Pain debounce time after a fall (`(time + 200) | 0`).
pub fn fall_pain_debounce(time: i32) -> i32 {
    time.wrapping_add(FALL_PAIN_DEBOUNCE)
}

/// Fall damage applies unless the no-falling dmflag is set and the
/// entity is a player.
pub fn fall_applies(is_player: bool, dmflags: i32) -> bool {
    is_player && (dmflags & DMFLAG_NO_FALLING) == 0
}

/// Holdable health after medkit (+25, int32-truncated).
pub fn holdable_health(max_health: i32) -> i32 {
    max_health.wrapping_add(HOLDABLE_HEAL)
}

/// Invulnerability deadline (`(time + 10000) | 0`).
pub fn invulnerability_deadline(time: i32) -> i32 {
    time.wrapping_add(INVULNERABILITY_TIME)
}

/// Flag priority on teleport: red, blue, neutral, none.
pub fn teleport_flag(red: bool, blue: bool, neutral: bool) -> i32 {
    if red {
        7 // PW_REDFLAG
    } else if blue {
        8 // PW_BLUEFLAG
    } else if neutral {
        9 // PW_NEUTRALFLAG
    } else {
        0 // PW_NONE
    }
}

/// Dropped flag count from the remaining powerup time
/// (`max(1, trunc(((powerupTime - time) | 0) / 1000))`).
pub fn flag_drop_count(powerup_time: i32, time: i32) -> i32 {
    let remaining = powerup_time.wrapping_sub(time) / 1000;
    remaining.max(1)
}

/// Harvester cube spawnflags: opposite team of the carrier.
pub fn cube_spawnflags(session_team: i32) -> i32 {
    if session_team == TEAM_RED {
        TEAM_BLUE
    } else {
        TEAM_RED
    }
}

// --- Live layer: ClientEventsContext ---
// Port of `clientEvents` + `useQ3Holdable` in
// `src/content/q3/team-arena/client-events.ts` (g_active.c): the
// two-slot predictable-event ring walk without consumption.

/// Client event state (two-slot ring mirrors).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClientEventState {
    pub event_sequence: i32,
    pub events: [i32; EVENT_RING_SLOTS],
    pub event_parms: [i32; EVENT_RING_SLOTS],
    pub e_type: i32,
    pub pain_debounce: i32,
    pub health: i32,
    pub max_health: i32,
    pub armor: i32,
    pub powerups: [i32; 16],
}

/// `ClientEventsContext` seam.
pub trait ClientEventsHost {
    fn time(&self) -> i32;
    fn dmflags(&self) -> i32;
    fn damage(&mut self, amount: i32, means: i32);
    fn fire_weapon(&mut self);
    fn primary_attack_allowed(&self) -> bool;
    fn record_holdable(&mut self, item: i32);
    fn teleport(&mut self);
    fn start_kamikaze(&mut self);
    fn drop_portal(&mut self);
    fn set_invulnerability(&mut self, deadline: i32);
}

/// Holdable-use outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldableOutcome {
    Teleport,
    Heal,
    Kamikaze,
    Portal,
    Invulnerable,
    NoOp,
}

/// `ClientEventsContext` live dispatcher.
pub struct ClientEventsContext {
    pub missionpack: bool,
}

impl ClientEventsContext {
    pub fn new(missionpack: bool) -> Self {
        Self { missionpack }
    }

    /// `clientEvents` — walks the ring from `old_sequence` (clamped)
    /// without consuming it.
    pub fn client_events<H: ClientEventsHost>(
        &self,
        host: &mut H,
        state: &mut ClientEventState,
        old_sequence: i32,
    ) {
        let oldest = oldest_event(state.event_sequence, old_sequence);
        let mut index = oldest;
        while index < state.event_sequence {
            let event = state.events[event_slot(index)];
            match event {
                11 | 12 => {
                    // EV_FALL_MEDIUM / EV_FALL_FAR
                    if state.e_type == 1 && fall_applies(true, host.dmflags()) {
                        state.pain_debounce = host.time().wrapping_add(FALL_PAIN_DEBOUNCE);
                        host.damage(fall_damage(event == 12), MOD_FALLING);
                    }
                }
                23 => {
                    // EV_FIRE_WEAPON
                    if host.primary_attack_allowed() {
                        host.fire_weapon();
                    }
                }
                25..=29 => {
                    // EV_USE_ITEM1..5
                    let holdable = event - 24;
                    self.use_holdable(host, state, holdable);
                }
                _ => {}
            }
            index = index.wrapping_add(1);
        }
    }

    /// `useQ3Holdable` — teleporter / medkit / kamikaze / portal /
    /// invulnerability (missionpack gates for 3..5).
    pub fn use_holdable<H: ClientEventsHost>(
        &self,
        host: &mut H,
        state: &mut ClientEventState,
        holdable: i32,
    ) -> HoldableOutcome {
        match holdable {
            1 => {
                // HI_TELEPORTER
                host.record_holdable(1);
                host.teleport();
                HoldableOutcome::Teleport
            }
            2 => {
                // HI_MEDKIT
                host.record_holdable(2);
                state.health = holdable_health(state.max_health);
                HoldableOutcome::Heal
            }
            3 if self.missionpack => {
                // HI_KAMIKAZE
                host.set_invulnerability(0);
                host.start_kamikaze();
                HoldableOutcome::Kamikaze
            }
            4 if self.missionpack => {
                // HI_PORTAL
                host.drop_portal();
                HoldableOutcome::Portal
            }
            5 if self.missionpack => {
                // HI_INVULNERABILITY
                host.set_invulnerability(invulnerability_deadline(host.time()));
                HoldableOutcome::Invulnerable
            }
            _ => HoldableOutcome::NoOp,
        }
    }

    /// Flag-drop count for a teleport (remaining seconds, min 1).
    pub fn flag_drop(powerup_time: i32, time: i32) -> i32 {
        flag_drop_count(powerup_time, time)
    }

    /// Harvester cube spawnflags from the session team.
    pub fn harvester_cube(session_team: i32) -> i32 {
        cube_spawnflags(session_team)
    }
}

// --- Live layer: Q3HoldableContext / useQ3Holdable / dropQ3TeleportObjectives ---
// Port of `Q3HoldableContext`, `useQ3Holdable` and `dropQ3TeleportObjectives`
// in `src/content/q3/team-arena/client-events.ts` (g_active.c: Holdable /
// teleport objectives). Host effects (rankings, weapon kamikaze, personal
// portal, item drops, spawn selection) stay behind the host seams below and
// are never faked; pure decision helpers reuse the kernels above.

/// `Q3HoldableContext` in `client-events.ts`: discriminator between
/// `baseq3` and `missionpack`. `missionpack` selects the kamikaze /
/// portal / invulnerability arms and the missionpack-only harvester cube
/// handling in `dropQ3TeleportObjectives`; the weaponruntime, combat
/// and personal-portal handles are host-bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3HoldableContext {
    pub missionpack: bool,
}

impl Q3HoldableContext {
    pub fn new(missionpack: bool) -> Self {
        Self { missionpack }
    }
    pub fn is_missionpack(&self) -> bool {
        self.missionpack
    }
}

/// `Q3HoldableContext` host seam: holdable effects that
/// `useQ3Holdable` dispatches. `teleport` is the orchestrator-provided
/// callback (`useTeleporter` in TS); rankings, kamikaze, portal sources
/// and invulnerability writes are host world effects and are never
/// faked here.
pub trait Q3HoldableHost {
    /// Rankings `useHoldable(slot, item)` (item 1..=5).
    fn record_holdable(&mut self, slot: i32, item: i32);
    /// Teleporter callback (`useTeleporter`): drops objectives and
    /// selects a spawn point. `slot` identifies the using client.
    fn teleport(&mut self, slot: i32);
    /// Health write for medkit (maxHealth + 25).
    fn set_health(&mut self, health: i32);
    /// `invulnerabilityTime` getter for portal/invuln logic.
    fn invulnerability_time(&self) -> i32;
    /// `invulnerabilityTime` write (0 for kamikaze, deadline for invuln).
    fn set_invulnerability(&mut self, deadline: i32);
    /// `weapons.startKamikaze` host effect.
    fn start_kamikaze(&mut self, slot: i32);
    /// `client.portalID` for portal arm selection.
    fn portal_id(&self) -> i32;
    /// `personalPortal.dropPortalSource` host effect.
    fn drop_portal_source(&mut self, slot: i32);
    /// `personalPortal.dropPortalDestination` host effect.
    fn drop_portal_destination(&mut self, slot: i32);
    /// Combat clock for invulnerability deadline.
    fn time(&self) -> i32;
    /// Client slot for host effects.
    fn slot(&self) -> i32;
}

/// Holdable dispatch outcome (mirrors `HoldableOutcome` shape).
pub type Q3HoldableOutcome = HoldableOutcome;

/// `useQ3Holdable` in `client-events.ts`: teleporter / medkit /
/// kamikaze / portal / invulnerability dispatch over the EV_USE_ITEM*
/// event numbers (25..=29). Missionpack gates arms 3..=5 exactly as TS.
pub fn use_q3_holdable<H: Q3HoldableHost>(
    context: &Q3HoldableContext,
    host: &mut H,
    state: &mut ClientEventState,
    event: i32,
) -> Q3HoldableOutcome {
    match event {
        25 => {
            // EV_USE_ITEM1: teleporter
            host.record_holdable(host.slot(), 1);
            let slot = host.slot();
            host.teleport(slot);
            HoldableOutcome::Teleport
        }
        26 => {
            // EV_USE_ITEM2: medkit
            host.record_holdable(host.slot(), 2);
            let health = holdable_health(state.max_health);
            host.set_health(health);
            state.health = health;
            HoldableOutcome::Heal
        }
        27 if context.missionpack => {
            // EV_USE_ITEM3: kamikaze
            host.set_invulnerability(0);
            host.start_kamikaze(host.slot());
            HoldableOutcome::Kamikaze
        }
        28 if context.missionpack => {
            // EV_USE_ITEM4: portal (source vs destination by portalID)
            if host.portal_id() != 0 {
                host.drop_portal_source(host.slot());
            } else {
                host.drop_portal_destination(host.slot());
            }
            HoldableOutcome::Portal
        }
        29 if context.missionpack => {
            // EV_USE_ITEM5: invulnerability
            let deadline = invulnerability_deadline(host.time());
            host.set_invulnerability(deadline);
            HoldableOutcome::Invulnerable
        }
        _ => HoldableOutcome::NoOp,
    }
}

/// Teleport objectives outcome: carried powerup, dropped flag count and
/// harvester cubes dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeleportObjectivesOutcome {
    pub powerup: i32,
    pub flag_count: i32,
    pub cubes_dropped: i32,
}

/// `dropQ3TeleportObjectives` host seam: item drops and powerup /
/// generic1 writes that `dropItem` / `findItem*` would perform. Item
/// tables are host-owned; the seam reports availability so the kernel
/// never fakes a drop.
pub trait TeleportObjectivesHost {
    /// Combat clock (`context.combat.time`).
    fn time(&self) -> i32;
    /// Whether the product is `missionpack`.
    fn is_missionpack(&self) -> bool;
    /// Gametype (`GT_HARVESTER` gate).
    fn game_type(&self) -> i32;
    /// `client.ps.powerups.get(powerup)` (0 when absent).
    fn powerup_time(&self, powerup: i32) -> i32;
    /// `client.ps.generic1` (harvester cube count).
    fn generic1(&self) -> i32;
    /// `client.sess.sessionTeam` (1 red, 2 blue).
    fn session_team(&self) -> i32;
    /// Whether `findItemForPowerup(product, powerup)` resolves.
    fn flag_item_available(&self, powerup: i32) -> bool;
    /// Whether `findItem(product, "Blue/Red Cube")` resolves.
    fn cube_item_available(&self, session_team: i32) -> bool;
    /// `dropItem` for the carried flag with computed count.
    fn drop_flag(&mut self, powerup: i32, count: i32);
    /// `dropItem` for one harvester cube with spawnflags.
    fn drop_cube(&mut self, spawnflags: i32);
    /// Clear the carried powerup (`ps.powerups.set(powerup, 0)`).
    fn clear_powerup(&mut self, powerup: i32);
    /// Clear harvester count (`ps.generic1 = 0`).
    fn clear_generic1(&mut self);
}

/// `dropQ3TeleportObjectives` in `client-events.ts`: drops the carried
/// flag (red > blue > neutral priority) with
/// `max(1, trunc((powerupTime - time)/1000))` and, under missionpack +
/// `GT_HARVESTER` + `generic1 > 0`, drops `generic1` cubes with
/// opposite-team spawnflags. Item-table misses leave the flag untouched
/// and still clear `generic1` exactly as TS, and powerup clearing only
/// follows a resolved flag drop.
pub fn drop_q3_teleport_objectives<H: TeleportObjectivesHost>(
    host: &mut H,
) -> TeleportObjectivesOutcome {
    let red = host.powerup_time(7) != 0;
    let blue = host.powerup_time(8) != 0;
    let neutral = host.powerup_time(9) != 0;
    let powerup = teleport_flag(red, blue, neutral);
    let mut flag_count = 0;
    if powerup != 0 && host.flag_item_available(powerup) {
        let pt = host.powerup_time(powerup);
        flag_count = flag_drop_count(pt, host.time());
        host.drop_flag(powerup, flag_count);
        host.clear_powerup(powerup);
    }
    let mut cubes_dropped = 0;
    if host.is_missionpack() && host.game_type() == GT_HARVESTER && host.generic1() > 0 {
        let count = host.generic1();
        if host.cube_item_available(host.session_team()) {
            let spawnflags = cube_spawnflags(host.session_team());
            for _ in 0..count {
                host.drop_cube(spawnflags);
            }
            cubes_dropped = count;
        }
        host.clear_generic1();
    }
    TeleportObjectivesOutcome {
        powerup,
        flag_count,
        cubes_dropped,
    }
}

/// `useTeleporter` host seam: spawn selection and player teleport.
/// The objectives step is `TeleportObjectivesHost` (supertrait);
/// spawn selection (`spawns.selectSpawnPoint`) and `teleportPlayer`
/// (world/combat pool) are host-owned and never faked here.
pub trait UseTeleporterHost: TeleportObjectivesHost {
    /// `spawns.selectSpawnPoint(origin)` (`origin` is `client.ps.origin`).
    fn select_spawn_point(&mut self, origin: [f64; 3]) -> ([f64; 3], [f64; 3]);
    /// `teleportPlayer` to the selected spawn.
    fn teleport_player(&mut self, origin: [f64; 3], angles: [f64; 3]);
}

/// `useTeleporter` in `client-events.ts`: drops carried teleport
/// objectives, selects a spawn point at the caller's `ps.origin`,
/// then teleports the player to it. Order matches TS exactly
/// (drops before spawn selection and teleport); the returned
/// outcome is the drop report from `drop_q3_teleport_objectives`.
pub fn use_teleporter<H: UseTeleporterHost>(
    host: &mut H,
    origin: [f64; 3],
) -> TeleportObjectivesOutcome {
    let outcome = drop_q3_teleport_objectives(host);
    let (spawn_origin, spawn_angles) = host.select_spawn_point(origin);
    host.teleport_player(spawn_origin, spawn_angles);
    outcome
}
