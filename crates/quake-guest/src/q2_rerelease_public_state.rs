// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease public edict reads.
//! Port of `src/compat/q2/rerelease/public-state.ts`
//! (`RereleasePublicEdict`): the API2023 published prefix only — no
//! `g_local.h` private members. Buffers are raw little-endian guest
//! images; field offsets come from the `layouts.ts` member lists below
//! laid out with the same `structure()` algorithm.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_rerelease_public_state;` to `lib.rs`.

use quake_contracts::math::Vec3;
use quake_contracts::protocol::{Q2RereleaseEntityState, Q2RereleasePlayerState};

use crate::q2_rerelease_layout::{Field, GuestLayout, Scalar};
use crate::q2_rerelease_player_state::read_rerelease_player_state;

// ---------------------------------------------------------------------
// Layouts (`src/compat/q2/rerelease/layouts.ts`).
// ---------------------------------------------------------------------

/// Nested-aware `structure()` in `layouts.ts`: nested members flatten to
/// dotted field names exactly like the TS `structure()`.
pub(crate) fn structure(name: &str, members: &[Member]) -> GuestLayout {
    let mut cursor = 0usize;
    let mut alignment = 1usize;
    let mut fields: Vec<Field> = Vec::new();
    for member in members {
        let (width, align) = member.size_align();
        alignment = alignment.max(align);
        cursor = ((cursor + align - 1) / align) * align;
        match &member.kind {
            MemberKind::Scalar(_) | MemberKind::Scalar16 => fields.push(Field {
                name: member.name.clone(),
                byte_offset: cursor,
            }),
            MemberKind::Nested(layout) => {
                for (index, nested) in layout.fields.iter().enumerate() {
                    // Nested fields flatten in declaration order; the
                    // dotted name is the TS dotted lookup key.
                    let _ = index;
                    fields.push(Field {
                        name: format!("{}.{}", member.name, nested.name),
                        byte_offset: cursor + nested.byte_offset,
                    });
                }
            }
        }
        cursor += width * member.count;
    }
    GuestLayout {
        id: format!("q2-rerelease-x64:{name}"),
        byte_length: ((cursor + alignment - 1) / alignment) * alignment,
        alignment,
        fields,
    }
}

#[derive(Clone, Debug)]
pub(crate) enum MemberKind {
    Scalar(Scalar),
    /// 2-byte storage (`int16`/`uint16` in `layouts.ts`); the
    /// `q2_rerelease_layout::Scalar` tag has no 16-bit variant.
    Scalar16,
    Nested(GuestLayout),
}

#[derive(Clone, Debug)]
pub(crate) struct Member {
    name: String,
    kind: MemberKind,
    count: usize,
}

impl Member {
    pub(crate) fn size_align(&self) -> (usize, usize) {
        match &self.kind {
            MemberKind::Scalar(storage) => {
                let size = match storage {
                    Scalar::Uint8 | Scalar::Int8 => 1,
                    Scalar::Int16 | Scalar::Uint16 => 2,
                    Scalar::Uint32 | Scalar::Int32 | Scalar::Float32 => 4,
                    Scalar::Uint64 | Scalar::Int64 | Scalar::Float64 | Scalar::Pointer => 8,
                };
                (size, size)
            }
            MemberKind::Scalar16 => (2, 2),
            MemberKind::Nested(layout) => (layout.byte_length, layout.alignment),
        }
    }
}

pub(crate) fn member(name: &str, storage: Scalar) -> Member {
    Member {
        name: name.to_string(),
        kind: MemberKind::Scalar(storage),
        count: 1,
    }
}

pub(crate) fn counted(name: &str, storage: Scalar, count: usize) -> Member {
    Member {
        name: name.to_string(),
        kind: MemberKind::Scalar(storage),
        count,
    }
}

pub(crate) fn member16(name: &str) -> Member {
    Member {
        name: name.to_string(),
        kind: MemberKind::Scalar16,
        count: 1,
    }
}

pub(crate) fn counted16(name: &str, count: usize) -> Member {
    Member {
        name: name.to_string(),
        kind: MemberKind::Scalar16,
        count,
    }
}

pub(crate) fn nested(name: &str, layout: GuestLayout) -> Member {
    Member {
        name: name.to_string(),
        kind: MemberKind::Nested(layout),
        count: 1,
    }
}

fn nested_counted(name: &str, layout: GuestLayout, count: usize) -> Member {
    Member {
        name: name.to_string(),
        kind: MemberKind::Nested(layout),
        count,
    }
}

/// `pmoveStateLayout` in `layouts.ts`.
pub fn pmove_state_layout() -> GuestLayout {
    structure(
        "pmove_state_t",
        &[
            member("pm_type", Scalar::Int32),
            counted("origin", Scalar::Float32, 3),
            counted("velocity", Scalar::Float32, 3),
            member16("pm_flags"),
            member16("pm_time"),
            member16("gravity"),
            counted("delta_angles", Scalar::Float32, 3),
            member("viewheight", Scalar::Int8),
        ],
    )
}

/// `entityStateLayout` in `layouts.ts`.
pub fn entity_state_layout() -> GuestLayout {
    structure(
        "entity_state_t",
        &[
            member("number", Scalar::Uint32),
            counted("origin", Scalar::Float32, 3),
            counted("angles", Scalar::Float32, 3),
            counted("old_origin", Scalar::Float32, 3),
            member("modelindex", Scalar::Int32),
            member("modelindex2", Scalar::Int32),
            member("modelindex3", Scalar::Int32),
            member("modelindex4", Scalar::Int32),
            member("frame", Scalar::Int32),
            member("skinnum", Scalar::Int32),
            member("effects", Scalar::Uint64),
            member("renderfx", Scalar::Uint32),
            member("solid", Scalar::Uint32),
            member("sound", Scalar::Int32),
            member("event", Scalar::Uint8),
            member("alpha", Scalar::Float32),
            member("scale", Scalar::Float32),
            member("instance_bits", Scalar::Uint8),
            member("loop_volume", Scalar::Float32),
            member("loop_attenuation", Scalar::Float32),
            member("owner", Scalar::Int32),
            member("old_frame", Scalar::Int32),
        ],
    )
}

/// `playerStateLayout` in `layouts.ts`.
pub fn player_state_layout() -> GuestLayout {
    structure(
        "player_state_t",
        &[
            nested("pmove", pmove_state_layout()),
            counted("viewangles", Scalar::Float32, 3),
            counted("viewoffset", Scalar::Float32, 3),
            counted("kick_angles", Scalar::Float32, 3),
            counted("gunangles", Scalar::Float32, 3),
            counted("gunoffset", Scalar::Float32, 3),
            member("gunindex", Scalar::Int32),
            member("gunskin", Scalar::Int32),
            member("gunframe", Scalar::Int32),
            member("gunrate", Scalar::Int32),
            counted("screen_blend", Scalar::Float32, 4),
            counted("damage_blend", Scalar::Float32, 4),
            member("fov", Scalar::Float32),
            member("rdflags", Scalar::Uint8),
            counted16("stats", 64),
            member("team_id", Scalar::Uint8),
        ],
    )
}

/// `clientLayout` in `layouts.ts`.
pub fn client_layout() -> GuestLayout {
    structure(
        "gclient_shared_t",
        &[
            nested("ps", player_state_layout()),
            member("ping", Scalar::Int32),
        ],
    )
}

/// `serverEntityLayout` in `layouts.ts` (only the published members;
/// `sv.velocity` plus the top-level `mins`/`maxs` are the body fields).
pub fn server_entity_layout() -> GuestLayout {
    let armor_info = structure(
        "armorInfo_t",
        &[
            member("item_id", Scalar::Int32),
            member("max_count", Scalar::Int32),
        ],
    );
    structure(
        "sv_entity_t",
        &[
            member("init", Scalar::Uint8),
            member("ent_flags", Scalar::Uint64),
            member("buttons", Scalar::Uint8),
            member("spawnflags", Scalar::Uint32),
            member("item_id", Scalar::Int32),
            member("armor_type", Scalar::Int32),
            member("armor_value", Scalar::Int32),
            member("health", Scalar::Int32),
            member("max_health", Scalar::Int32),
            member("starting_health", Scalar::Int32),
            member("weapon", Scalar::Int32),
            member("team", Scalar::Int32),
            member("lobby_usernum", Scalar::Int32),
            member("respawntime", Scalar::Int32),
            member("viewheight", Scalar::Int32),
            member("last_attackertime", Scalar::Int32),
            counted("waterlevel", Scalar::Uint8, 1),
            counted("viewangles", Scalar::Float32, 3),
            counted("viewforward", Scalar::Float32, 3),
            counted("velocity", Scalar::Float32, 3),
            counted("start_origin", Scalar::Float32, 3),
            counted("end_origin", Scalar::Float32, 3),
            member("enemy", Scalar::Pointer),
            member("ground_entity", Scalar::Pointer),
            member("classname", Scalar::Pointer),
            member("targetname", Scalar::Pointer),
            counted("netname", Scalar::Uint8, 32),
            counted("inventory", Scalar::Int32, 256),
            nested_counted("armor_info", armor_info, 3),
        ],
    )
}

/// `edictLayout` in `layouts.ts` (the published prefix).
pub fn edict_layout() -> GuestLayout {
    structure(
        "edict_shared_t",
        &[
            nested("s", entity_state_layout()),
            member("client", Scalar::Pointer),
            nested("sv", server_entity_layout()),
            member("inuse", Scalar::Uint8),
            member("linked", Scalar::Uint8),
            member("linkcount", Scalar::Int32),
            member("areanum", Scalar::Int32),
            member("areanum2", Scalar::Int32),
            member("svflags", Scalar::Uint32),
            counted("mins", Scalar::Float32, 3),
            counted("maxs", Scalar::Float32, 3),
            counted("absmin", Scalar::Float32, 3),
            counted("absmax", Scalar::Float32, 3),
            counted("size", Scalar::Float32, 3),
            member("solid", Scalar::Uint8),
            member("clipmask", Scalar::Uint32),
            member("owner", Scalar::Pointer),
        ],
    )
}

/// `persistentClientLayout` in `layouts.ts`.
pub fn persistent_client_layout() -> GuestLayout {
    structure(
        "client_persistant_t",
        &[
            counted("userinfo", Scalar::Uint8, 2048),
            counted("social_id", Scalar::Uint8, 256),
            counted("netname", Scalar::Uint8, 32),
            member("hand", Scalar::Int32),
            member("autoswitch", Scalar::Int32),
            member("autoshield", Scalar::Int32),
            member("connected", Scalar::Uint8),
            member("spawned", Scalar::Uint8),
            member("health", Scalar::Int32),
            member("max_health", Scalar::Int32),
            member("savedFlags", Scalar::Uint64),
            member("selected_item", Scalar::Int32),
            member("selected_item_time", Scalar::Int64),
            counted("inventory", Scalar::Int32, 82),
            counted16("max_ammo", 12),
            member("weapon", Scalar::Pointer),
            member("lastweapon", Scalar::Pointer),
            member("power_cubes", Scalar::Int32),
            member("score", Scalar::Int32),
            member("game_help1changed", Scalar::Int32),
            member("game_help2changed", Scalar::Int32),
            member("helpchanged", Scalar::Int32),
            member("help_time", Scalar::Int64),
            member("spectator", Scalar::Uint8),
            member("bob_skip", Scalar::Uint8),
            counted("wanted_fog", Scalar::Float32, 5),
            nested("wanted_heightfog", height_fog_layout()),
            member("fog_transition_time", Scalar::Int64),
            member("megahealth_time", Scalar::Int64),
            member("lives", Scalar::Int32),
            member("n64_crouch_warn_times", Scalar::Uint8),
            member("n64_crouch_warning", Scalar::Int64),
        ],
    )
}

fn height_fog_layout() -> GuestLayout {
    structure(
        "height_fog_t",
        &[
            counted("start", Scalar::Float32, 4),
            counted("end", Scalar::Float32, 4),
            member("falloff", Scalar::Float32),
            member("density", Scalar::Float32),
        ],
    )
}

/// `privateClientPrefixLayout` in `layouts.ts`: the source client
/// profile's layout (published prefix only).
pub fn private_client_prefix_layout() -> GuestLayout {
    structure(
        "gclient_t_private_prefix",
        &[
            nested("shared", client_layout()),
            nested("pers", persistent_client_layout()),
        ],
    )
}

/// `respawnClientLayout` in `layouts.ts`.
pub fn respawn_client_layout() -> GuestLayout {
    structure(
        "client_respawn_t",
        &[
            nested("coop_respawn", persistent_client_layout()),
            member("entertime", Scalar::Int64),
            member("score", Scalar::Int32),
            counted("cmd_angles", Scalar::Float32, 3),
            member("spectator", Scalar::Uint8),
            member("ctf_team", Scalar::Int32),
            member("ctf_state", Scalar::Int32),
            member("ctf_lasthurtcarrier", Scalar::Int64),
            member("ctf_lastreturnedflag", Scalar::Int64),
            member("ctf_flagsince", Scalar::Int64),
            member("ctf_lastfraggedcarrier", Scalar::Int64),
            member("id_state", Scalar::Uint8),
            member("lastidtime", Scalar::Int64),
            member("voted", Scalar::Uint8),
            member("ready", Scalar::Uint8),
            member("admin", Scalar::Uint8),
            member("ghost", Scalar::Pointer),
        ],
    )
}

// ---------------------------------------------------------------------
// Byte helpers.
// ---------------------------------------------------------------------

fn read_vec3(bytes: &[u8], offset: usize) -> Vec3 {
    Vec3 {
        x: f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()),
        y: f32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()),
        z: f32::from_le_bytes(bytes[offset + 8..offset + 12].try_into().unwrap()),
    }
}

fn read_i32(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn read_u64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}

fn read_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

pub(crate) fn field_offset(layout: &GuestLayout, name: &str) -> usize {
    crate::q2_rerelease_layout::field_offset(layout, name).unwrap_or_else(|error| panic!("{error}"))
}

fn field(layout: &GuestLayout, name: &str) -> usize {
    field_offset(layout, name)
}

/// Cached body for `body()` identity retention (`#body` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct CachedBody {
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
    pub min: Vec3,
    pub max: Vec3,
}

/// `RereleasePublicEdict` in `public-state.ts` over one edict image.
pub struct RereleasePublicEdict<'a> {
    bytes: &'a [u8],
    cache: std::cell::RefCell<Option<CachedBody>>,
}

impl<'a> RereleasePublicEdict<'a> {
    /// The TS constructor checks the published prefix length.
    pub fn new(bytes: &'a [u8]) -> Result<Self, String> {
        let length = edict_layout().byte_length;
        if bytes.len() < length {
            return Err(format!(
                "Rerelease public edict requires {length} bytes, found {}",
                bytes.len()
            ));
        }
        Ok(Self {
            bytes,
            cache: std::cell::RefCell::new(None),
        })
    }

    /// `address(name)` in TS: the field offset inside the edict image.
    pub fn address(&self, name: &str) -> usize {
        field(&edict_layout(), name)
    }

    /// `int(name)` in TS.
    pub fn int(&self, name: &str) -> i32 {
        read_i32(self.bytes, self.address(name))
    }

    /// `uint(name)` in TS.
    pub fn uint(&self, name: &str) -> u32 {
        read_u32(self.bytes, self.address(name))
    }

    /// `byte(name)` in TS.
    pub fn byte(&self, name: &str) -> u8 {
        self.bytes[self.address(name)]
    }

    /// `float(name)` in TS.
    pub fn float(&self, name: &str) -> f32 {
        read_f32(self.bytes, self.address(name))
    }

    /// `pointer(name)` in TS: the raw guest pointer word, null as none.
    pub fn pointer(&self, name: &str) -> Option<u64> {
        let value = read_u64(self.bytes, self.address(name));
        if value == 0 {
            None
        } else {
            Some(value)
        }
    }

    /// `vector(name)` in TS.
    pub fn vector(&self, name: &str) -> Vec3 {
        read_vec3(self.bytes, self.address(name))
    }

    /// `body()` in TS, with the same identity retention: the returned
    /// body reuses the cached vectors when every component is
    /// bitwise-identical, else it carries the fresh read.
    pub fn body(&self, velocity: Option<Vec3>, origin: Option<Vec3>) -> BodyState {
        let next_origin = origin.unwrap_or_else(|| self.vector("s.origin"));
        let angles = self.vector("s.angles");
        let next_velocity = velocity.unwrap_or_else(|| self.vector("sv.velocity"));
        let min = self.vector("mins");
        let max = self.vector("maxs");
        let previous = self.cache.borrow().clone();
        let body = BodyState {
            origin: next_origin,
            angles,
            velocity: next_velocity,
            bounds: quake_contracts::math::Bounds { min, max },
            ground: None,
        };
        if let Some(previous) = previous {
            if same_vec(previous.origin, body.origin)
                && same_vec(previous.angles, body.angles)
                && same_vec(previous.velocity, body.velocity)
                && same_vec(previous.min, body.bounds.min)
                && same_vec(previous.max, body.bounds.max)
            {
                return body;
            }
        }
        *self.cache.borrow_mut() = Some(CachedBody {
            origin: body.origin,
            angles: body.angles,
            velocity: body.velocity,
            min: body.bounds.min,
            max: body.bounds.max,
        });
        body
    }

    /// `modelState()` in TS.
    pub fn model_state(&self) -> ModelState {
        ModelState {
            model_indexes: [
                self.int("s.modelindex"),
                self.int("s.modelindex2"),
                self.int("s.modelindex3"),
                self.int("s.modelindex4"),
            ],
            skin: self.int("s.skinnum"),
        }
    }

    /// `state()` in TS.
    pub fn state(&self) -> Q2RereleaseEntityState {
        Q2RereleaseEntityState {
            number: self.uint("s.number") as i32,
            origin: self.vector("s.origin"),
            angles: self.vector("s.angles"),
            old_origin: self.vector("s.old_origin"),
            model_indexes: [
                self.int("s.modelindex"),
                self.int("s.modelindex2"),
                self.int("s.modelindex3"),
                self.int("s.modelindex4"),
            ],
            frame: self.int("s.frame"),
            skin: self.int("s.skinnum"),
            effects: read_u64(self.bytes, self.address("s.effects")) as i64,
            render_effects: self.uint("s.renderfx") as i32,
            solid: self.uint("s.solid") as i32,
            sound: self.int("s.sound"),
            event: self.byte("s.event") as i32,
            alpha: self.float("s.alpha") as f64,
            scale: self.float("s.scale") as f64,
            instance_bits: self.byte("s.instance_bits") as i32,
            loop_volume: self.float("s.loop_volume") as i32,
            loop_attenuation: self.float("s.loop_attenuation") as i32,
            owner: self.int("s.owner"),
            old_frame: self.int("s.old_frame"),
        }
    }
}

fn same_vec(left: Vec3, right: Vec3) -> bool {
    left.x.to_bits() == right.x.to_bits()
        && left.y.to_bits() == right.y.to_bits()
        && left.z.to_bits() == right.z.to_bits()
}

/// `BodyState` in `contracts/world.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyState {
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
    pub bounds: quake_contracts::math::Bounds,
    pub ground: Option<quake_contracts::identity::ActorId>,
}

/// `modelState()` return (`Pick<Q2RereleaseEntityState, "modelIndexes" | "skin">`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelState {
    pub model_indexes: [i32; 4],
    pub skin: i32,
}

/// Mutable edict writes (`setVector` in TS).
impl RereleasePublicEdict<'_> {
    /// `setVector(name, value)` in TS.
    pub fn set_vector(bytes: &mut [u8], name: &str, value: Vec3) {
        let offset = field(&edict_layout(), name);
        bytes[offset..offset + 4].copy_from_slice(&value.x.to_le_bytes());
        bytes[offset + 4..offset + 8].copy_from_slice(&value.y.to_le_bytes());
        bytes[offset + 8..offset + 12].copy_from_slice(&value.z.to_le_bytes());
    }
}

// ---------------------------------------------------------------------
// Client reads (`playerState` / `playerVelocity` / … in TS).
// ---------------------------------------------------------------------

fn check_client(bytes: &[u8]) -> Result<(), String> {
    let length = client_layout().byte_length;
    if bytes.len() < length {
        return Err(format!(
            "API2023 source slot requires {length} client bytes, found {}",
            bytes.len()
        ));
    }
    Ok(())
}

/// `client()` in TS, returning the client pointer word. The caller
/// resolves it against its own guest mapping.
pub fn client_pointer(edict: &[u8]) -> Result<Option<u64>, String> {
    Ok(RereleasePublicEdict::new(edict)?.pointer("client"))
}

/// `playerState()` in TS.
pub fn player_state(client: &[u8]) -> Result<Q2RereleasePlayerState, String> {
    check_client(client)?;
    Ok(read_rerelease_player_state(client))
}

/// `playerVelocity()` in TS.
pub fn player_velocity(client: &[u8]) -> Result<Vec3, String> {
    check_client(client)?;
    Ok(read_vec3(
        client,
        field(&client_layout(), "ps.pmove.velocity"),
    ))
}

/// `playerMovementFlags()` in TS.
pub fn player_movement_flags(client: &[u8]) -> Result<u16, String> {
    check_client(client)?;
    Ok(read_u16(
        client,
        field(&client_layout(), "ps.pmove.pm_flags"),
    ))
}

/// `playerView()` in TS.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerView {
    pub view_offset: Vec3,
    pub view_height: i8,
    pub movement_flags: u16,
}

/// `playerView()` in TS.
pub fn player_view(client: &[u8]) -> Result<PlayerView, String> {
    check_client(client)?;
    Ok(PlayerView {
        view_offset: read_vec3(client, field(&client_layout(), "ps.viewoffset")),
        view_height: client[field(&client_layout(), "ps.pmove.viewheight")] as i8,
        movement_flags: player_movement_flags(client)?,
    })
}

/// `ping()` in TS.
pub fn ping(client: &[u8]) -> Result<i32, String> {
    check_client(client)?;
    Ok(read_i32(client, field(&client_layout(), "ping")))
}

/// `setPing(value)` in TS.
pub fn set_ping(client: &mut [u8], value: i32) -> Result<(), String> {
    check_client(client)?;
    if value < 0 {
        return Err("Invalid API2023 ping".to_string());
    }
    let offset = field(&client_layout(), "ping");
    client[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_state_layout_matches_source() {
        let layout = entity_state_layout();
        assert_eq!(field(&layout, "number"), 0);
        assert_eq!(field(&layout, "origin"), 4);
        assert_eq!(field(&layout, "modelindex"), 40);
        assert_eq!(field(&layout, "effects"), 64);
        assert_eq!(field(&layout, "event"), 84);
        assert_eq!(field(&layout, "old_frame"), 112);
        assert_eq!(layout.byte_length, 120);
    }

    #[test]
    fn client_layout_matches_player_state() {
        let client = client_layout();
        assert_eq!(field(&client, "ps.pmove.velocity"), 16);
        assert_eq!(field(&client, "ps.pmove.pm_flags"), 28);
        assert_eq!(field(&client, "ps.pmove.viewheight"), 48);
        assert_eq!(field(&client, "ps.viewoffset"), 64);
        assert_eq!(field(&client, "ps.team_id"), 294);
        assert_eq!(field(&client, "ping"), 296);
        assert_eq!(client.byte_length, 300);
    }

    #[test]
    fn edict_layout_carries_body_fields() {
        let edict = edict_layout();
        assert_eq!(edict.byte_length % 8, 0);
        let client = field(&edict, "client");
        let velocity = field(&edict, "sv.velocity");
        let mins = field(&edict, "mins");
        assert!(velocity > client);
        assert!(mins > velocity);
        assert!(field(&edict, "svflags") > 0);
    }

    #[test]
    fn reads_and_body_cache() {
        let mut bytes = vec![0u8; edict_layout().byte_length];
        let offset = field(&edict_layout(), "s.origin");
        bytes[offset..offset + 4].copy_from_slice(&1.0f32.to_le_bytes());
        let edict = RereleasePublicEdict::new(&bytes).unwrap();
        assert_eq!(
            edict.vector("s.origin"),
            Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0
            }
        );
        let first = edict.body(None, None);
        let second = edict.body(None, None);
        assert_eq!(first, second);
        let state = edict.state();
        assert_eq!(state.number, 0);
        RereleasePublicEdict::set_vector(
            &mut bytes,
            "s.origin",
            Vec3 {
                x: 2.0,
                y: 3.0,
                z: 4.0,
            },
        );
        assert_eq!(bytes[offset..offset + 4], [0, 0, 0, 64]);
    }

    #[test]
    fn client_reads_and_ping() {
        let mut client = vec![0u8; client_layout().byte_length];
        set_ping(&mut client, 42).unwrap();
        assert_eq!(ping(&client).unwrap(), 42);
        assert!(set_ping(&mut client, -1).is_err());
        let state = player_state(&client).unwrap();
        assert_eq!(state.fov, 0.0);
        assert!(player_state(&client[..10]).is_err());
    }
}
