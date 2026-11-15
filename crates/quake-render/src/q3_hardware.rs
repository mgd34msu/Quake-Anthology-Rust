// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 hardware classification (port of `src/render/q3-hardware.ts`, from
//! linux_glimp.c startup classification).

/// `Q3Hardware` in `render/q3-hardware.ts`.
pub const Q3_HARDWARE_GENERIC: &str = "generic";
pub const Q3_HARDWARE_3DFX: &str = "3dfx";
pub const Q3_HARDWARE_RIVA128: &str = "riva128";
pub const Q3_HARDWARE_RAGEPRO: &str = "ragepro";
pub const Q3_HARDWARE_PERMEDIA2: &str = "permedia2";

/// Lazy hardware view in `render/q3-hardware.ts`: both getters re-read the
/// classifier on each access.
pub struct Q3EffectHardware {
    read: Box<dyn Fn() -> &'static str>,
}

impl Q3EffectHardware {
    pub fn new(read: Box<dyn Fn() -> &'static str>) -> Self {
        Self { read }
    }

    pub fn hardware(&self) -> &'static str {
        if (self.read)() == Q3_HARDWARE_RAGEPRO {
            "ragepro"
        } else {
            "generic"
        }
    }

    pub fn hardware_type(&self) -> &'static str {
        if (self.read)() == Q3_HARDWARE_RAGEPRO {
            "rage-pro"
        } else {
            "generic"
        }
    }
}

/// `q3Hardware` in `render/q3-hardware.ts` (case-insensitive substring match).
pub fn q3_hardware(renderer: &str) -> &'static str {
    let name = renderer.to_lowercase();
    if name.contains("banshee") || name.contains("voodoo_graphics") {
        return Q3_HARDWARE_3DFX;
    }
    if name.contains("rage pro") || name.contains("ragepro") {
        return Q3_HARDWARE_RAGEPRO;
    }
    if name.contains("permedia2") {
        return Q3_HARDWARE_PERMEDIA2;
    }
    if name.contains("riva 128") {
        return Q3_HARDWARE_RIVA128;
    }
    Q3_HARDWARE_GENERIC
}

/// `q3HardwareNumber` in `render/q3-hardware.ts`.
pub fn q3_hardware_number(hardware: &str) -> u8 {
    match hardware {
        "generic" => 0,
        "3dfx" => 1,
        "riva128" => 2,
        "ragepro" => 3,
        "permedia2" => 4,
        _ => 0,
    }
}

#[cfg(test)]
mod tests;
