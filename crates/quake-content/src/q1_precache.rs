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

/// Saved precache tables (`Q1PrecacheTables` in `precache.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct PrecacheTables {
    pub phase: Phase,
    pub models: Vec<String>,
    pub sounds: Vec<String>,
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

    /// Snapshot the tables (`captureFoundation` precache leg).
    pub fn snapshot(&self) -> PrecacheTables {
        PrecacheTables {
            phase: self.phase,
            models: self.models.clone(),
            sounds: self.sounds.clone(),
        }
    }

    fn valid_entry(path: &str) -> bool {
        !path.is_empty()
            && path.chars().next().is_some_and(|c| c as u32 > 32)
            && !path.contains('\0')
    }

    fn validate_tables(names: &[String]) -> Result<(), String> {
        if names.first().map(String::as_str) != Some("") {
            return Err("Saved Q1 precache slot zero must be empty".to_string());
        }
        for (index, path) in names.iter().enumerate() {
            if index != 0 && !Self::valid_entry(path) {
                return Err("Invalid saved Q1 precache declaration".to_string());
            }
            if names.iter().take(index).any(|prev| prev == path) {
                return Err("Invalid saved Q1 precache declaration".to_string());
            }
        }
        Ok(())
    }

    /// `restore(tables)`: TS `restore` throw semantics over the live
    /// registry. Requires a fresh loading registry, validates both
    /// tables, then replaces them and the phase.
    pub fn restore(&mut self, tables: &PrecacheTables) -> Result<(), String> {
        if self.phase != Phase::Loading || self.models.len() != 1 || self.sounds.len() != 1 {
            return Err("Restore Q1 precaches into a fresh registry".to_string());
        }
        Self::validate_tables(&tables.models)?;
        Self::validate_tables(&tables.sounds)?;
        self.models.clone_from(&tables.models);
        self.sounds.clone_from(&tables.sounds);
        self.phase = tables.phase;
        Ok(())
    }

    /// `beginWorld(path, inlineModels)` throw form.
    pub fn begin_world_checked(&mut self, path: &str, inline_models: i64) -> Result<(), String> {
        if self.phase != Phase::Loading || self.models.len() != 1 || self.sounds.len() != 1 {
            return Err("Q1 world precaches must precede source spawn declarations".to_string());
        }
        if inline_models < 0 {
            return Err("Invalid Q1 inline model count".to_string());
        }
        self.model_checked(path)?;
        for ordinal in 1..=inline_models {
            self.model_checked(&format!("*{ordinal}"))?;
        }
        Ok(())
    }

    /// `model(path)` throw form.
    pub fn model_checked(&mut self, path: &str) -> Result<(), String> {
        if self.phase != Phase::Loading {
            return Err("Q1 precache can only be done in spawn functions".to_string());
        }
        if !Self::valid_entry(path) {
            return Err("Invalid Q1 precache string".to_string());
        }
        if !self.models.iter().any(|name| name == path) {
            self.models.push(path.to_string());
        }
        Ok(())
    }

    /// `sound(path)` throw form.
    pub fn sound_checked(&mut self, path: &str) -> Result<(), String> {
        if self.phase != Phase::Loading {
            return Err("Q1 precache can only be done in spawn functions".to_string());
        }
        if !Self::valid_entry(path) {
            return Err("Invalid Q1 precache string".to_string());
        }
        if !self.sounds.iter().any(|name| name == path) {
            self.sounds.push(path.to_string());
        }
        Ok(())
    }
}
