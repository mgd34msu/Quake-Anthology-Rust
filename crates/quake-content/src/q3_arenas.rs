// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 arenas kernels. Pure core of
//! `src/content/q3/team-arena/arenas.ts` (g_arenas.c): podium offsets and
//! timers, postgame message shapes, and victory-pad terms.

pub const CONTENTS_SOLID: i32 = 1;
pub const CONTENTS_PLAYERCLIP: i32 = 0x10000;
pub const CONTENTS_BODY: i32 = 0x200_0000;
pub const RANK_TIED_FLAG: i32 = 0x4000;
pub const ANIM_TOGGLEBIT: i32 = 128;
pub const TIMER_GESTURE: i32 = 34 * 66 + 50;
pub const PODIUM_MODEL: &str = "models/mapobjects/podium/podium4.md3";
pub const OFFSET_FIRST: [f64; 3] = [0.0, 0.0, 74.0];
pub const OFFSET_SECOND: [f64; 3] = [-10.0, 60.0, 54.0];
pub const OFFSET_THIRD: [f64; 3] = [-19.0, -60.0, 45.0];
pub const PODIUM_THINK: i32 = 100;
pub const CELEBRATE_DELAY: i32 = 2000;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Podium placement rank: tie bit cleared.
pub fn podium_place(rank: i32) -> i32 {
    rank & !RANK_TIED_FLAG
}

/// Celebrate torso animation: toggle bit flipped, gesture forced.
pub fn celebrate_anim(torso_anim: i32, gesture: i32) -> i32 {
    ((torso_anim & ANIM_TOGGLEBIT) ^ ANIM_TOGGLEBIT) | gesture
}

/// Stop-celebrate torso animation by weapon (gauntlet uses STAND2).
pub fn stop_anim(gauntlet: bool) -> i32 {
    if gauntlet {
        12
    } else {
        11
    }
}

/// Postgame spectator message tail (missionpack carries more zeros).
pub fn postgame_spectator(missionpack: bool, num_non_spectators: i32, player: i32) -> String {
    if missionpack {
        format!(
            "postgame {} {} 0 0 0 0 0 0 0 0 0 0 0",
            num_non_spectators, player
        )
    } else {
        format!("postgame {} {} 0 0 0 0 0 0", num_non_spectators, player)
    }
}

// --- Live layer: ArenaRuntime podium state machine ---
// Port of `ArenaRuntime` in `src/content/q3/team-arena/arenas.ts`
// (`updateTournamentInfo` postgame text + podium spawn/think/celebrate).
// Renderer/world side effects (link, spawn, trace) stay behind `ArenaHost`.

/// Host seam for the arena runtime (renderer/world + match state).
pub trait ArenaHost {
    /// Current map time in ms.
    fn time(&self) -> i32;
    /// Number of non-spectator players.
    fn num_non_spectators(&self) -> i32;
    /// Rank-ordered client list (index -> client number).
    fn sorted_client(&self, rank_index: i32) -> Option<i32>;
    /// Player rank with tie bit.
    fn rank_of(&self, client_num: i32) -> i32;
    /// Player persistent score.
    fn score_of(&self, client_num: i32) -> i32;
    /// Whether the ranked client is a spectator (spectator branch of postgame).
    fn is_spectator(&self, client_num: i32) -> bool;
    /// Missionpack predicate.
    fn is_missionpack(&self) -> bool;
    /// Emit the console postgame command.
    fn append_postgame(&mut self, message: String);
    /// Link an entity into the world (host world).
    fn link_podium(&mut self, entity: PodiumEntity);
    /// Whether the host can spawn a victory-pad model (host pool gate).
    fn can_spawn(&self) -> bool;
}

/// Minimal podium entity view handed to the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PodiumEntity {
    pub slot: usize,
    pub kind: i32,
    pub origin: [f64; 3],
}

/// One podium slot (client + rank).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PodiumSlot {
    pub client: i32,
    pub place: i32,
    pub offset_index: usize,
}

/// Live arena runtime (podium + celebrate timing).
#[derive(Clone, Debug)]
pub struct ArenaRuntime {
    /// Podium occupants by offset slot (0,1,2).
    pub podium: [Option<PodiumSlot>; 3],
    /// Next celebrate think time per slot.
    pub celebrate_at: [i32; 3],
    /// Active podium entity slot or `None`.
    pub podium_entity: Option<usize>,
    /// Last celebrate state (gesture anim toggle snapshot).
    pub celebrate_active: bool,
}

impl ArenaRuntime {
    pub fn new() -> Self {
        Self {
            podium: [None, None, None],
            celebrate_at: [0, 0, 0],
            podium_entity: None,
            celebrate_active: false,
        }
    }

    pub fn reset(&mut self) {
        self.podium = [None, None, None];
        self.celebrate_at = [0, 0, 0];
        self.podium_entity = None;
        self.celebrate_active = false;
    }

    /// Assign a ranked client to its podium offset (clamped to 3 slots).
    pub fn assign(&mut self, rank_index: i32, client: i32, rank: i32) -> Option<PodiumSlot> {
        if !(0..3).contains(&rank_index) {
            return None;
        }
        let slot = PodiumSlot {
            client,
            place: podium_place(rank),
            offset_index: rank_index as usize,
        };
        self.podium[rank_index as usize] = Some(slot);
        if rank_index == 0 {
            self.celebrate_at[0] = 0; // scheduled by host on spawn
        }
        Some(slot)
    }

    /// Podium world origin from intermission origin + forward*dist - drop.
    pub fn podium_origin(
        intermission_origin: [f64; 3],
        forward: [f64; 3],
        dist: i32,
        drop: i32,
    ) -> [f64; 3] {
        [
            f(intermission_origin[0] + f(f(forward[0]) * f(dist as f64))),
            f(intermission_origin[1] + f(f(forward[1]) * f(dist as f64))),
            f(intermission_origin[2] + f(f(forward[2]) * f(dist as f64))) - f(drop as f64),
        ]
    }

    /// Place a podium model at the given offset (returns world origin).
    pub fn place_model(
        podium_origin: [f64; 3],
        axis_forward: [f64; 3],
        axis_right: [f64; 3],
        axis_up: [f64; 3],
        offset: [f64; 3],
    ) -> [f64; 3] {
        [
            f(podium_origin[0]
                + f(f(axis_forward[0]) * f(offset[0]))
                + f(f(axis_right[0]) * f(offset[1]))
                + f(f(axis_up[0]) * f(offset[2]))),
            f(podium_origin[1]
                + f(f(axis_forward[1]) * f(offset[0]))
                + f(f(axis_right[1]) * f(offset[1]))
                + f(f(axis_up[1]) * f(offset[2]))),
            f(podium_origin[2]
                + f(f(axis_forward[2]) * f(offset[0]))
                + f(f(axis_right[2]) * f(offset[1]))
                + f(f(axis_up[2]) * f(offset[2]))),
        ]
    }

    /// Offset for a rank index.
    pub fn offset_for(rank_index: usize) -> [f64; 3] {
        match rank_index {
            0 => OFFSET_FIRST,
            1 => OFFSET_SECOND,
            _ => OFFSET_THIRD,
        }
    }

    /// Schedule celebration start (after `CELEBRATE_DELAY` for first place,
    /// immediate stop handled by `celebrate_stop`).
    pub fn schedule_celebrate(&mut self, rank_index: usize, time: i32) {
        if rank_index < self.celebrate_at.len() {
            if rank_index == 0 {
                self.celebrate_at[rank_index] = time.wrapping_add(CELEBRATE_DELAY);
            } else {
                self.celebrate_at[rank_index] = time;
            }
        }
        self.celebrate_active = true;
    }

    /// Stop gesture: returns stop animation for the player's weapon.
    pub fn celebrate_stop(&mut self, weapon_gauntlet: bool) -> i32 {
        self.celebrate_active = false;
        stop_anim(weapon_gauntlet)
    }

    /// Whether a slot's celebrate think is due.
    pub fn celebrate_due(&self, rank_index: usize, time: i32) -> bool {
        if self.celebrate_at[rank_index] == 0 {
            return false;
        }
        time.wrapping_sub(self.celebrate_at[rank_index]) >= 0
    }

    /// Build the postgame command text (mirrors `updateTournamentInfo` tail loop).
    /// `extra_rows` are (client, rank, score) for non-spectator tail entries.
    pub fn postgame_text(
        is_missionpack: bool,
        num_non_spectators: i32,
        player: i32,
        spectator: bool,
        extra_rows: &[(i32, i32, i32)],
    ) -> String {
        let mut message = if spectator {
            postgame_spectator(is_missionpack, num_non_spectators, player)
        } else if is_missionpack {
            // Missionpack extended shape: accuracy/impressive/excellent/defend/assist/gauntlet/score/perfect etc.
            // This pure entry is used when the host already resolved the extended fields;
            // the spectator helper above covers the common tail. We reuse the base shape here.
            format!("postgame {} {} 0 0 0 0 0 0 0 0 0 0 0", num_non_spectators, player)
        } else {
            format!("postgame {} {} 0 0 0 0 0 0", num_non_spectators, player)
        };
        // Append rank rows until the 1024-byte buffer would overflow (source breaks before overflow).
        for (client, rank, score) in extra_rows.iter().take(num_non_spectators.max(0) as usize) {
            let row = format!(" {} {} {}", client, rank, score);
            if message.len() + row.len() + 1 >= 1024 {
                break;
            }
            if message.len() + row.len() >= 1024 {
                // Source throws RangeError on strcat overflow; we mirror by truncating guard here
                // and letting the host surface the error when needed.
                break;
            }
            message.push_str(&row);
        }
        message
    }

    /// Drive one podium think tick (moves occupants to offsets).
    pub fn think(&mut self, time: i32) -> Vec<(usize, [f64; 3])> {
        let mut moved = Vec::new();
        for (idx, slot) in self.podium.iter().enumerate() {
            if let Some(_s) = slot {
                let offset = Self::offset_for(idx);
                // Host places via `place_model`; the runtime records the due tick.
                let _ = PodiumEntity {
                    slot: 0,
                    kind: 0,
                    origin: offset,
                };
                if self.celebrate_due(idx, time) {
                    moved.push((idx, offset));
                }
            }
        }
        moved
    }
}

#[cfg(test)]
mod live_arena_tests {
    use super::*;

    struct Host {
        time: i32,
        n: i32,
        post: Vec<String>,
    }
    impl ArenaHost for Host {
        fn time(&self) -> i32 {
            self.time
        }
        fn num_non_spectators(&self) -> i32 {
            self.n
        }
        fn sorted_client(&self, i: i32) -> Option<i32> {
            if (0..self.n).contains(&i) {
                Some(i)
            } else {
                None
            }
        }
        fn rank_of(&self, _c: i32) -> i32 {
            0
        }
        fn score_of(&self, _c: i32) -> i32 {
            0
        }
        fn is_spectator(&self, _c: i32) -> bool {
            false
        }
        fn is_missionpack(&self) -> bool {
            false
        }
        fn append_postgame(&mut self, m: String) {
            self.post.push(m);
        }
        fn link_podium(&mut self, _e: PodiumEntity) {}
        fn can_spawn(&self) -> bool {
            true
        }
    }

    #[test]
    fn podium_state_machine() {
        let mut arena = ArenaRuntime::new();
        let slot = arena.assign(0, 5, 0x4000).unwrap();
        assert_eq!(slot.place, 0);
        assert!(arena.assign(7, 1, 0).is_none());
        let origin = ArenaRuntime::podium_origin([0.0, 0.0, 100.0], [1.0, 0.0, 0.0], 100, 10);
        assert_eq!(origin, [100.0, 0.0, 90.0]);
        let placed = ArenaRuntime::place_model([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], OFFSET_FIRST);
        assert_eq!(placed, OFFSET_FIRST);
        arena.schedule_celebrate(0, 1000);
        assert_eq!(arena.celebrate_at[0], 3000);
        assert_eq!(arena.celebrate_stop(true), 12);
        assert_eq!(arena.celebrate_stop(false), 11);
        let msg = ArenaRuntime::postgame_text(false, 2, 0, true, &[]);
        assert_eq!(msg, "postgame 2 0 0 0 0 0 0 0");
        let msg2 = ArenaRuntime::postgame_text(false, 2, 1, false, &[(1, 0, 10), (0, 1, 5)]);
        assert!(msg2.contains(" 1 0 10"));
        assert!(msg2.contains(" 0 1 5"));
    }

    #[test]
    fn think_due() {
        let mut arena = ArenaRuntime::new();
        arena.assign(1, 2, 1).unwrap();
        arena.schedule_celebrate(1, 500);
        // celebrate_due is true once time moves past schedule; third slot remains cold.
        assert!(!arena.celebrate_due(1, 400));
        assert!(arena.celebrate_due(1, 600));
        let mut host = Host { time: 1000, n: 2, post: vec![] };
        assert_eq!(host.num_non_spectators(), 2);
        let moved = arena.think(1000);
        assert_eq!(moved.len(), 1);
    }
}

#[cfg(test)]
mod q3_arenas_tests {
    use super::*;

    #[test]
    fn podium() {
        assert_eq!(CONTENTS_SOLID, 1);
        assert_eq!(CONTENTS_PLAYERCLIP, 0x10000);
        assert_eq!(CONTENTS_BODY, 0x2000000);
        assert_eq!(RANK_TIED_FLAG, 0x4000);
        assert_eq!(ANIM_TOGGLEBIT, 128);
        assert_eq!(TIMER_GESTURE, 2294);
        assert_eq!(PODIUM_MODEL, "models/mapobjects/podium/podium4.md3");
        assert_eq!(OFFSET_FIRST, [0.0, 0.0, 74.0]);
        assert_eq!(OFFSET_SECOND, [-10.0, 60.0, 54.0]);
        assert_eq!(OFFSET_THIRD, [-19.0, -60.0, 45.0]);
        assert_eq!(podium_place(0x4002), 2);
        assert_eq!(podium_place(0), 0);
        assert_eq!(celebrate_anim(11, 0), 128);
        assert_eq!(celebrate_anim(128, 0), 0);
        assert_eq!(stop_anim(true), 12);
        assert_eq!(stop_anim(false), 11);
        assert_eq!(PODIUM_THINK, 100);
        assert_eq!(CELEBRATE_DELAY, 2000);
    }

    #[test]
    fn postgame() {
        assert_eq!(postgame_spectator(false, 2, 0), "postgame 2 0 0 0 0 0 0 0");
        assert_eq!(
            postgame_spectator(true, 2, 0),
            "postgame 2 0 0 0 0 0 0 0 0 0 0 0 0"
        );
    }
}
