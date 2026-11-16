// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 effect kernels. Pure core of
//! `src/content/q3/presentation/effects.ts` (cg_effects.c): local-entity
//! timing terms, spawn offsets, and explosion jitter.

pub const SMOKE_SEED: u32 = 0x92;
pub const BUBBLE_LIFETIME: i32 = 1000;
pub const BUBBLE_LIFETIME_RAND: f64 = 250.0;
pub const SPAWN_EFFECT_DURATION: i32 = 500;
pub const SPAWN_Z_BASE: f64 = -24.0;
pub const SPAWN_Z_MISSIONPACK: f64 = 16.0;
pub const EXPLOSION_JITTER_MASK: i32 = 63;
pub const EXPLOSION_ORIGIN_SHIFT: f64 = 16.0;
pub const MAX_RAND: i32 = 32767;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Lifetime rate: 1 / (end - start).
pub fn life_rate(start: i32, end: i32) -> f64 {
    f(1.0 / f((end.wrapping_sub(start)) as f64))
}

/// Seconds from ms (float32 chained).
pub fn seconds(time: i32) -> f64 {
    f(f(time as f64) / 1000.0)
}

/// Byte modulation of a unit value.
pub fn byte_modulate(value: f64) -> i32 {
    (f(f(value) * 255.0) as i32) & 255
}

/// Bubble end time: time + 1000 plus random jitter up to 250.
pub fn bubble_end_time(time: i32, unit: f64) -> i32 {
    (f(f((time.wrapping_add(1000)) as f64) + f(unit * BUBBLE_LIFETIME_RAND))) as i32
}

/// Smoke end time: start + duration.
pub fn smoke_end_time(start: i32, duration: f64) -> i32 {
    f(f(start as f64) + f(duration)) as i32
}

/// Spawn-effect end time: time + 500.
pub fn spawn_end_time(time: i32) -> i32 {
    time.wrapping_add(SPAWN_EFFECT_DURATION)
}

/// Spawn-effect Z offset by product.
pub fn spawn_z_offset(missionpack: bool) -> f64 {
    if missionpack {
        SPAWN_Z_MISSIONPACK
    } else {
        SPAWN_Z_BASE
    }
}

/// Explosion start jitter: rand & 63 subtracted from time.
pub fn explosion_start(time: i32, rand: i32) -> i32 {
    time.wrapping_sub(rand & EXPLOSION_JITTER_MASK)
}

/// Random float from a 15-bit VM rand value.
pub fn random_from_rand(rand: i32) -> f64 {
    f((rand & MAX_RAND) as f64 / MAX_RAND as f64)
}

/// Crandom from a unit random: 2 * (r - 0.5).
pub fn crandom_from(unit: f64) -> f64 {
    f(2.0 * f(unit - 0.5))
}

// --- Live layer: ClientEffects ---
// Port of `ClientEffects` in `src/content/q3/presentation/effects.ts`:
// option gates, smoke-seed stream, timed effect planning over the kernels.

/// `EffectImports` seam.
pub trait EffectImportsHost {
    fn random_integer(&mut self) -> i32;
    fn start_sound(&mut self, origin: [f64; 3], entity: i32, channel: i32, sound: i32);
}

/// `EffectOptions` snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectOptions {
    pub no_projectile_trail: bool,
    pub blood: bool,
    pub gibs: bool,
    pub score_plum: bool,
    pub ragepro: bool,
}

impl Default for EffectOptions {
    fn default() -> Self {
        Self {
            no_projectile_trail: false,
            blood: true,
            gibs: true,
            score_plum: true,
            ragepro: false,
        }
    }
}

/// Timed local-entity plan for one effect.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectPlan {
    pub start: i32,
    pub end: i32,
    pub life_rate: f64,
    pub kind: &'static str,
}

/// `ClientEffects` live state machine.
#[derive(Debug)]
pub struct ClientEffects {
    pub options: EffectOptions,
    pub time: i32,
    smoke_seed: u32,
    last_score_z: f64,
}

impl ClientEffects {
    pub fn new(options: EffectOptions, time: i32) -> Self {
        Self {
            options,
            time,
            smoke_seed: SMOKE_SEED,
            last_score_z: 0.0,
        }
    }

    /// Validated 15-bit VM rand step.
    pub fn rand<H: EffectImportsHost>(&mut self, host: &mut H) -> Result<i32, String> {
        let value = host.random_integer();
        if !(0..=MAX_RAND).contains(&value) {
            return Err("cgame rand() must return a 15-bit integer".to_string());
        }
        Ok(value)
    }

    pub fn random<H: EffectImportsHost>(&mut self, host: &mut H) -> Result<f64, String> {
        Ok(random_from_rand(self.rand(host)?))
    }

    pub fn crandom<H: EffectImportsHost>(&mut self, host: &mut H) -> Result<f64, String> {
        Ok(crandom_from(self.random(host)?))
    }

    /// Smoke rotation from the qRandom stream (360-degree span).
    pub fn smoke_rotation(&mut self) -> f64 {
        // Numerical Recipes LCG over the seed stream.
        self.smoke_seed = self.smoke_seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let value = (self.smoke_seed >> 8) as f64 / 16777216.0;
        f(value * 360.0)
    }

    /// Bubble count along a trail (`spacing` divisor gate).
    pub fn bubble_count(&self, spacing: f64, length: f64, first: i32) -> Result<i32, String> {
        if !spacing.is_finite() || (spacing as i32) < 1 || spacing > 2147483647.0 {
            return Err("Bubble spacing must have a positive integer divisor".to_string());
        }
        if self.options.no_projectile_trail {
            return Ok(0);
        }
        let first = first as f64;
        if first >= length {
            return Ok(0);
        }
        Ok(((length - first) / spacing).trunc() as i32 + 1)
    }

    /// Bubble end time for one bubble.
    pub fn bubble_end<H: EffectImportsHost>(&mut self, host: &mut H) -> Result<i32, String> {
        let unit = self.random(host)?;
        Ok(bubble_end_time(self.time, unit))
    }

    /// Smoke plan: fade-in aware life rate.
    pub fn smoke_plan(&self, start: i32, fade_in: i32, duration: f64) -> EffectPlan {
        let end = smoke_end_time(start, duration);
        let rate_start = if fade_in > start { fade_in } else { start };
        EffectPlan {
            start,
            end,
            life_rate: life_rate(rate_start, end),
            kind: "move-scale-fade",
        }
    }

    /// Spawn-effect Z offset by product.
    pub fn spawn_z(&self, missionpack: bool) -> f64 {
        spawn_z_offset(missionpack)
    }

    /// Explosion start with rand jitter (`& 63`).
    pub fn explosion_start<H: EffectImportsHost>(&mut self, host: &mut H) -> Result<i32, String> {
        let rand = self.rand(host)?;
        Ok(explosion_start(self.time, rand))
    }

    /// Gib launch count (head + 9 fragments when gibs enabled).
    pub fn gib_count(&self) -> i32 {
        if !self.options.blood {
            0
        } else if self.options.gibs {
            10
        } else {
            1
        }
    }

    /// Big-explode debris count.
    pub fn explode_count(&self) -> i32 {
        if self.options.blood {
            5
        } else {
            0
        }
    }

    /// Score-plum spawn Z (snaps to `origin - 20` inside the ±20 band).
    pub fn score_plum_z(&mut self, origin_z: f64) -> f64 {
        let z = f(origin_z);
        let last = self.last_score_z;
        let base = if z >= f(last - 20.0) && z <= f(last + 20.0) {
            f(z - 20.0)
        } else {
            z
        };
        self.last_score_z = z;
        base
    }

    /// Hit-sound index from `rand & 3` (0-1 → first, 2 → second).
    pub fn hit_sound_choice<H: EffectImportsHost>(&mut self, host: &mut H) -> Result<usize, String> {
        let choice = self.rand(host)? & 3;
        Ok(if choice < 2 {
            0
        } else if choice == 2 {
            1
        } else {
            2
        })
    }
}

#[cfg(test)]
mod q3_effects_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(SMOKE_SEED, 0x92);
        assert_eq!(BUBBLE_LIFETIME, 1000);
        assert_eq!(SPAWN_EFFECT_DURATION, 500);
        assert_eq!(SPAWN_Z_BASE, -24.0);
        assert_eq!(SPAWN_Z_MISSIONPACK, 16.0);
        assert_eq!(EXPLOSION_JITTER_MASK, 63);
        assert_eq!(MAX_RAND, 32767);
    }

    #[test]
    fn timing() {
        assert_eq!(life_rate(0, 1000), f(1.0 / f(1000.0)));
        assert_eq!(seconds(2000), 2.0);
        assert_eq!(byte_modulate(1.0), 255);
        assert_eq!(byte_modulate(0.5), 127);
        assert_eq!(byte_modulate(0.0), 0);
        assert_eq!(bubble_end_time(1000, 0.0), 2000);
        assert_eq!(bubble_end_time(1000, 1.0), 2250);
        assert_eq!(smoke_end_time(1000, 250.0), 1250);
        assert_eq!(spawn_end_time(1000), 1500);
        assert_eq!(spawn_z_offset(false), -24.0);
        assert_eq!(spawn_z_offset(true), 16.0);
        assert_eq!(explosion_start(1000, 64), 1000);
        assert_eq!(explosion_start(1000, 63), 937);
        assert_eq!(random_from_rand(32767), 1.0);
        assert_eq!(random_from_rand(0), 0.0);
        assert_eq!(crandom_from(0.5), 0.0);
        assert_eq!(crandom_from(1.0), 1.0);
        assert_eq!(crandom_from(0.0), -1.0);
        assert_eq!(EXPLOSION_ORIGIN_SHIFT, 16.0);
    }
}
