// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 worldspawn precache tables. Pure core of
//! `src/content/q1/foundation/precache-world.ts` plus the
//! `precache.ts` registry state machine.

/// Worldspawn sound precaches in source order.
pub const WORLD_SOUNDS: [&str; 63] = [
    "weapons/r_exp3.wav",
    "weapons/rocket1i.wav",
    "weapons/sgun1.wav",
    "weapons/guncock.wav",
    "weapons/ric1.wav",
    "weapons/ric2.wav",
    "weapons/ric3.wav",
    "weapons/spike2.wav",
    "weapons/tink1.wav",
    "weapons/grenade.wav",
    "weapons/bounce.wav",
    "weapons/shotgn2.wav",
    "demon/dland2.wav",
    "misc/h2ohit1.wav",
    "items/itembk2.wav",
    "player/plyrjmp8.wav",
    "player/land.wav",
    "player/land2.wav",
    "player/drown1.wav",
    "player/drown2.wav",
    "player/gasp1.wav",
    "player/gasp2.wav",
    "player/h2odeath.wav",
    "misc/talk.wav",
    "player/teledth1.wav",
    "misc/r_tele1.wav",
    "misc/r_tele2.wav",
    "misc/r_tele3.wav",
    "misc/r_tele4.wav",
    "misc/r_tele5.wav",
    "weapons/lock4.wav",
    "weapons/pkup.wav",
    "items/armor1.wav",
    "weapons/lhit.wav",
    "weapons/lstart.wav",
    "items/damage3.wav",
    "misc/power.wav",
    "player/gib.wav",
    "player/udeath.wav",
    "player/tornoff2.wav",
    "player/pain1.wav",
    "player/pain2.wav",
    "player/pain3.wav",
    "player/pain4.wav",
    "player/pain5.wav",
    "player/pain6.wav",
    "player/death1.wav",
    "player/death2.wav",
    "player/death3.wav",
    "player/death4.wav",
    "player/death5.wav",
    "weapons/ax1.wav",
    "player/axhit1.wav",
    "player/axhit2.wav",
    "player/h2ojump.wav",
    "player/slimbrn2.wav",
    "player/inh2o.wav",
    "player/inlava.wav",
    "misc/outwater.wav",
    "player/lburn1.wav",
    "player/lburn2.wav",
    "misc/water1.wav",
    "misc/water2.wav",
];

/// Worldspawn model precaches in source order.
pub const WORLD_MODELS: [&str; 26] = [
    "progs/player.mdl",
    "progs/eyes.mdl",
    "progs/h_player.mdl",
    "progs/gib1.mdl",
    "progs/gib2.mdl",
    "progs/gib3.mdl",
    "progs/s_bubble.spr",
    "progs/s_explod.spr",
    "progs/v_axe.mdl",
    "progs/v_shot.mdl",
    "progs/v_nail.mdl",
    "progs/v_rock.mdl",
    "progs/v_shot2.mdl",
    "progs/v_nail2.mdl",
    "progs/v_rock2.mdl",
    "progs/bolt.mdl",
    "progs/bolt2.mdl",
    "progs/bolt3.mdl",
    "progs/lavaball.mdl",
    "progs/missile.mdl",
    "progs/grenade.mdl",
    "progs/spike.mdl",
    "progs/s_spike.mdl",
    "progs/backpack.mdl",
    "progs/zom_gib.mdl",
    "progs/v_light.mdl",
];

/// Registry phase.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Loading,
    Frozen,
}

/// Precache registry: slot zero is the empty string, names are
/// deduplicated, and declarations freeze the table.
pub struct PrecacheRegistry {
    pub phase: Phase,
    pub models: Vec<String>,
    pub sounds: Vec<String>,
}

impl Default for PrecacheRegistry {
    fn default() -> PrecacheRegistry {
        PrecacheRegistry::new()
    }
}

impl PrecacheRegistry {
    pub fn new() -> PrecacheRegistry {
        PrecacheRegistry {
            phase: Phase::Loading,
            models: vec![String::new()],
            sounds: vec![String::new()],
        }
    }

    /// World begin: only a fresh registry with the slot-zero empties.
    pub fn begin_world(&mut self, _path: &str, inline_models: usize) -> bool {
        if self.phase != Phase::Loading || self.models.len() != 1 || self.sounds.len() != 1 {
            return false;
        }
        self.model(_path);
        for ordinal in 1..=inline_models {
            self.model(&format!("*{ordinal}"));
        }
        true
    }

    fn declare(&mut self, path: &str, names: &mut Vec<String>) -> bool {
        if self.phase != Phase::Loading {
            return false;
        }
        if path.is_empty()
            || path.chars().next().is_none_or(|c| c as u32 <= 32)
            || path.contains('\0')
        {
            return false;
        }
        if !names.iter().any(|name| name == path) {
            names.push(path.to_string());
        }
        true
    }

    pub fn model(&mut self, path: &str) -> bool {
        let mut names = std::mem::take(&mut self.models);
        let ok = self.declare(path, &mut names);
        self.models = names;
        ok
    }

    pub fn sound(&mut self, path: &str) -> bool {
        let mut names = std::mem::take(&mut self.sounds);
        let ok = self.declare(path, &mut names);
        self.sounds = names;
        ok
    }

    pub fn freeze(&mut self) {
        self.phase = Phase::Frozen;
    }

    /// Inline model name for an ordinal.
    pub fn inline_model(ordinal: usize) -> String {
        format!("*{ordinal}")
    }

    /// World precache order: sounds then models.
    pub fn world_order() -> Vec<String> {
        let mut order: Vec<String> = WORLD_SOUNDS.iter().map(|name| name.to_string()).collect();
        order.extend(WORLD_MODELS.iter().map(|name| name.to_string()));
        order
    }
}

#[cfg(test)]
mod q1_precache_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(WORLD_SOUNDS.len(), 63);
        assert_eq!(WORLD_MODELS.len(), 26);
        assert_eq!(WORLD_SOUNDS[0], "weapons/r_exp3.wav");
        assert_eq!(WORLD_SOUNDS[62], "misc/water2.wav");
        assert_eq!(WORLD_MODELS[0], "progs/player.mdl");
        assert_eq!(WORLD_MODELS[25], "progs/v_light.mdl");
        assert_eq!(PrecacheRegistry::inline_model(3), "*3");
        assert_eq!(PrecacheRegistry::world_order().len(), 89);
    }

    #[test]
    fn registry() {
        let mut registry = PrecacheRegistry::new();
        assert_eq!(registry.phase, Phase::Loading);
        assert!(registry.begin_world("start.bsp", 2));
        assert!(registry.model("progs/player.mdl"));
        assert!(registry.model("progs/player.mdl"));
        assert_eq!(registry.models.len(), 5);
        assert!(!registry.model(""));
        assert!(!registry.model(" bad"));
        assert!(registry.sound("weapons/grenade.wav"));
        registry.freeze();
        assert_eq!(registry.phase, Phase::Frozen);
        assert!(!registry.model("other.mdl"));
        let mut stale = PrecacheRegistry::new();
        stale.model("a");
        assert!(!stale.begin_world("x", 0));
    }
}
