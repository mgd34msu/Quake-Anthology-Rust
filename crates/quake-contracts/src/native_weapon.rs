// SPDX-License-Identifier: GPL-2.0-or-later
//! Native weapon behavior declarations.
//! Port of `src/contracts/native-weapon-behavior.ts`.
//! Offsets are bytes; v1 fixes storage widths and calling conventions.

/// Registration record layout.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponRegistrationLayout {
    pub byte_length: i64,
    pub name: i64,
    pub tag: i64,
    pub callback: i64,
}

/// One function entrypoint with an optional registration record.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponEntry {
    pub rva: i64,
    pub registration: Option<NativeWeaponRegistration>,
}

/// Entry registration record.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponRegistration {
    pub rva: i64,
    pub name: String,
    pub tag: i64,
    pub layout: NativeWeaponRegistrationLayout,
}

/// Console command used for equipment/ammunition.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponCommand {
    pub arguments: Vec<String>,
    pub tail: String,
}

/// One cvar assignment.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponCvar {
    pub name: String,
    pub value: String,
}

/// Entity field offsets.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponEntityFields {
    pub byte_length: i64,
    pub origin: i64,
    pub angles: i64,
    pub velocity: i64,
    pub client: i64,
    pub owner: i64,
    pub view_height: i64,
    pub generation: i64,
    pub next_think: i64,
    pub think_callback: i64,
    pub think_registration: i64,
    pub touch_callback: i64,
}

/// Client field offsets.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponClientFields {
    pub byte_length: i64,
    pub weapon: i64,
    pub view_angles: i64,
    pub forward: i64,
}

/// Calls under one typed signature.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponCallGroup {
    pub signature: String,
    pub calls: Vec<NativeWeaponEntry>,
}

/// Full native weapon declaration record.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponBehaviorDeclaration {
    pub version: i64,
    pub kind: String,
    pub abi: String,
    pub artifact_path: String,
    pub artifact_digest: String,
    pub id: String,
    pub title: String,
    pub role: String,
    pub aspect: String,
    pub entity: NativeWeaponEntityFields,
    pub client: NativeWeaponClientFields,
    pub equipped_weapon: NativeWeaponEquippedWeapon,
    pub time: NativeWeaponTime,
    pub think: NativeWeaponThink,
    pub allocate: NativeWeaponAllocate,
    pub free: NativeWeaponFree,
    pub projectile_touch: NativeWeaponEntry,
    pub equip: NativeWeaponCallGroup,
    pub launch: NativeWeaponCallGroup,
    pub activate_rva: Option<i64>,
    pub fire_rva: i64,
    pub initialization_classes: Vec<String>,
    pub equipment: Vec<NativeWeaponCommand>,
    pub ammunition: NativeWeaponCommand,
    pub initial_cvars: Vec<NativeWeaponCvar>,
    pub provisioning_cvars: Vec<NativeWeaponCvar>,
}

/// Equipped-weapon record.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponEquippedWeapon {
    pub byte_length: i64,
    pub callback: i64,
    pub expected: NativeWeaponEntry,
}

/// Time source.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponTime {
    pub storage: String,
    pub rva: i64,
}

/// Think entry.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponThink {
    pub signature: String,
    pub tag: i64,
    pub registration: NativeWeaponRegistrationLayout,
}

/// Allocate entry.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponAllocate {
    pub signature: String,
    pub entry: NativeWeaponEntry,
}

/// Free entry.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponFree {
    pub signature: String,
    pub entry: NativeWeaponEntry,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> NativeWeaponRegistrationLayout {
        NativeWeaponRegistrationLayout {
            byte_length: 24,
            name: 0,
            tag: 8,
            callback: 16,
        }
    }

    #[test]
    fn registration_name_is_optional_on_entry() {
        // `NativeWeaponEntry` in `contracts/native-weapon-behavior.ts`:
        // `registration?: NativeWeaponRegistration`.
        let bare = NativeWeaponEntry {
            rva: 0x1000,
            registration: None,
        };
        assert_eq!(bare.rva, 0x1000);
        assert!(bare.registration.is_none());
        let registered = NativeWeaponEntry {
            rva: 0x2000,
            registration: Some(NativeWeaponRegistration {
                rva: 0x2000,
                name: "fire".to_string(),
                tag: 1,
                layout: layout(),
            }),
        };
        assert_eq!(
            registered.registration.as_ref().unwrap().name,
            "fire"
        );
    }

    #[test]
    fn empty_command_tail_is_allowed() {
        // Equipment/ammunition commands carry their argument tail; an
        // empty tail is the plain command name.
        let command = NativeWeaponCommand {
            arguments: vec!["give".to_string(), "shells".to_string()],
            tail: String::new(),
        };
        assert_eq!(command.arguments.len(), 2);
        assert!(command.tail.is_empty());
    }

    #[test]
    fn declaration_carries_entity_and_client_fields() {
        // `NativeWeaponBehaviorDeclaration` v1 fixes storage widths; the
        // entity/client field records round-trip as data.
        let entity = NativeWeaponEntityFields {
            byte_length: 512,
            origin: 0,
            angles: 12,
            velocity: 24,
            client: 36,
            owner: 40,
            view_height: 44,
            generation: 48,
            next_think: 52,
            think_callback: 56,
            think_registration: 60,
            touch_callback: 64,
        };
        assert!(entity.think_callback > entity.next_think);
        let client = NativeWeaponClientFields {
            byte_length: 64,
            weapon: 0,
            view_angles: 4,
            forward: 16,
        };
        assert_eq!(client.byte_length, 64);
    }
}
