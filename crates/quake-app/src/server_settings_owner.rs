// SPDX-License-Identifier: GPL-2.0-or-later
//! Server settings owner over the cvar registry.
//! Port of `cvarServerSettingsOwner` from `src/settings/server/cvars.ts`
//! (`projected`/`merged` projections, `read`/`write` with live vs staged
//! application). The owner is a pair of functions threading a
//! `&mut CvarRegistry` instead of a TS object with closures.

use crate::server_common::ServerSettingTarget;
use quake_core::cvars::CvarRegistry;

/// `ServerSettingValues` (`{ desired, effective }`).
#[derive(Clone, Debug, PartialEq)]
pub struct ServerSettingValues {
    pub desired: String,
    pub effective: String,
}

fn target_name(target: &ServerSettingTarget) -> &str {
    match target {
        ServerSettingTarget::Value { name } | ServerSettingTarget::Bit { name, .. } => name,
    }
}

/// JS `Number(value)` reduced by `&`/`|` bit ops (`ToInt32`).
fn js_bits(value: &str) -> i32 {
    let text = value.trim();
    if text.is_empty() {
        return 0;
    }
    let parsed = if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        i64::from_str_radix(hex, 16).unwrap_or(0) as f64
    } else {
        text.parse::<f64>().unwrap_or(f64::NAN)
    };
    if parsed.is_nan() || parsed.is_infinite() {
        return 0;
    }
    parsed.trunc() as i32
}

/// `projected(target, value)`.
fn projected(target: &ServerSettingTarget, value: &str) -> String {
    match target {
        ServerSettingTarget::Value { .. } => value.to_string(),
        ServerSettingTarget::Bit { mask, inverted, .. } => {
            let enabled = (js_bits(value) & *mask as i32) != 0;
            if enabled != *inverted {
                "1".to_string()
            } else {
                "0".to_string()
            }
        }
    }
}

/// `merged(target, current, value)`.
fn merged(target: &ServerSettingTarget, current: &str, value: &str) -> String {
    match target {
        ServerSettingTarget::Value { .. } => value.to_string(),
        ServerSettingTarget::Bit { mask, inverted, .. } => {
            let enabled = (value == "1") != *inverted;
            let bits = js_bits(current);
            let combined = if enabled {
                bits | *mask as i32
            } else {
                bits & !(*mask as i32)
            };
            (combined as u32).to_string()
        }
    }
}

fn require(registry: &CvarRegistry, target: &ServerSettingTarget) -> Result<(String, Option<String>), String> {
    let name = target_name(target);
    let read = registry
        .get(name)
        .ok_or_else(|| format!("Server setting has no cvar owner: {name}"))?;
    Ok((read.value, read.latched_value))
}

/// `ServerSettingsOwner.read`.
pub fn server_setting_read(
    registry: &CvarRegistry,
    target: &ServerSettingTarget,
) -> Result<ServerSettingValues, String> {
    let (value, latched) = require(registry, target)?;
    Ok(ServerSettingValues {
        effective: projected(target, &value),
        desired: projected(target, latched.as_deref().unwrap_or(&value)),
    })
}

/// `ServerSettingsOwner.write` (`apply_at == "live"` applies now,
/// anything else stages; `initializing` sets directly).
pub fn server_setting_write(
    registry: &mut CvarRegistry,
    target: &ServerSettingTarget,
    value: &str,
    apply_at: &str,
    initializing: bool,
) -> Result<(), String> {
    let name = target_name(target).to_string();
    let (current, latched) = require(registry, target)?;
    let desired = merged(target, latched.as_deref().unwrap_or(&current), value);
    if initializing {
        registry.set(&name, &desired);
        return Ok(());
    }
    if apply_at != "live" {
        registry.stage(&name, &desired);
        return Ok(());
    }
    let effective = merged(target, &current, value);
    registry.set(&name, &effective);
    if desired != effective {
        registry.stage(&name, &desired);
    }
    Ok(())
}

#[cfg(test)]
mod server_settings_owner_tests {
    use super::*;
    use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;

    fn registry() -> CvarRegistry {
        let owner = create_identity_owner("test");
        let mut registry = CvarRegistry::new(
            CommandDialect::Q3,
            CommandContext {
                session: owner.session().clone(),
                origin: CommandOrigin::LocalConsole,
                producer: None,
            },
        );
        registry.register("sv_gravity", "800", 0);
        registry.register("sv_flags", "2", 0);
        registry
    }

    #[test]
    fn read_write_cycle() {
        let mut registry = registry();
        let value_target = ServerSettingTarget::Value { name: "sv_gravity".to_string() };
        let values = server_setting_read(&registry, &value_target).unwrap();
        assert_eq!((values.effective.as_str(), values.desired.as_str()), ("800", "800"));
        server_setting_write(&mut registry, &value_target, "700", "next-map", false).unwrap();
        let values = server_setting_read(&registry, &value_target).unwrap();
        assert_eq!((values.effective.as_str(), values.desired.as_str()), ("800", "700"));
        server_setting_write(&mut registry, &value_target, "600", "live", false).unwrap();
        let values = server_setting_read(&registry, &value_target).unwrap();
        assert_eq!((values.effective.as_str(), values.desired.as_str()), ("600", "700"));
        server_setting_write(&mut registry, &value_target, "650", "live", true).unwrap();
        assert_eq!(server_setting_read(&registry, &value_target).unwrap().effective, "650");
        let missing = ServerSettingTarget::Value { name: "nope".to_string() };
        assert!(server_setting_read(&registry, &missing).is_err());
    }

    #[test]
    fn bit_targets() {
        let mut registry = registry();
        let bit = ServerSettingTarget::Bit { name: "sv_flags".to_string(), mask: 2, inverted: false };
        assert_eq!(server_setting_read(&registry, &bit).unwrap().effective, "1");
        server_setting_write(&mut registry, &bit, "0", "live", false).unwrap();
        assert_eq!(registry.get("sv_flags").unwrap().value, "0");
        assert_eq!(server_setting_read(&registry, &bit).unwrap().effective, "0");
    }
}
