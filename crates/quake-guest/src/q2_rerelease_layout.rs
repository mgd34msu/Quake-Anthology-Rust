// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease import/export table layouts.
//! Pure core of `src/compat/q2/rerelease/layouts.ts` (`structure`,
//! `importTableLayout`, `exportTableLayout`, `fieldOffset`):
//! field alignment, padding, nested flattening, and the game
//! export table splice.

/// Scalar storage tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    Uint8,
    Int8,
    Int16,
    Uint16,
    Uint32,
    Int32,
    Uint64,
    Int64,
    Float32,
    Float64,
    Pointer,
}

fn size_of(storage: Scalar) -> usize {
    match storage {
        Scalar::Uint8 | Scalar::Int8 => 1,
        Scalar::Int16 | Scalar::Uint16 => 2,
        Scalar::Uint32 | Scalar::Int32 | Scalar::Float32 => 4,
        Scalar::Uint64 | Scalar::Int64 | Scalar::Float64 | Scalar::Pointer => 8,
    }
}

/// Layout member kind: a scalar array or a nested layout.
#[derive(Clone, Debug, PartialEq)]
pub enum MemberKind {
    Scalar(Scalar),
    Nested(GuestLayout),
}

/// Layout member.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub name: String,
    pub kind: MemberKind,
    pub count: usize,
    pub packed: bool,
}

impl Member {
    fn size_align(&self) -> (usize, usize) {
        match &self.kind {
            MemberKind::Scalar(storage) => {
                let size = size_of(*storage);
                (size, if self.packed { 1 } else { size })
            }
            MemberKind::Nested(layout) => (layout.byte_length, layout.alignment),
        }
    }
}

fn member(name: &str, storage: Scalar) -> Member {
    Member { name: name.to_string(), kind: MemberKind::Scalar(storage), count: 1, packed: false }
}

fn counted_member(name: &str, storage: Scalar, count: usize) -> Member {
    Member { name: name.to_string(), kind: MemberKind::Scalar(storage), count, packed: false }
}

fn nested_member(name: &str, layout: GuestLayout) -> Member {
    Member { name: name.to_string(), kind: MemberKind::Nested(layout), count: 1, packed: false }
}

fn nested_counted(name: &str, layout: GuestLayout, count: usize) -> Member {
    Member { name: name.to_string(), kind: MemberKind::Nested(layout), count, packed: false }
}

/// Laid-out field.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub byte_offset: usize,
}

/// Guest layout.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestLayout {
    pub id: String,
    pub byte_length: usize,
    pub alignment: usize,
    pub fields: Vec<Field>,
}

/// `structure`.
pub fn structure(name: &str, members: &[Member]) -> GuestLayout {
    let mut cursor = 0usize;
    let mut alignment = 1usize;
    let mut fields: Vec<Field> = Vec::new();
    for member in members {
        let (width, member_alignment) = member.size_align();
        alignment = alignment.max(member_alignment);
        cursor = ((cursor + member_alignment - 1) / member_alignment) * member_alignment;
        match &member.kind {
            MemberKind::Scalar(_) => {
                fields.push(Field { name: member.name.clone(), byte_offset: cursor });
            }
            MemberKind::Nested(layout) => {
                for index in 0..member.count {
                    for nested in &layout.fields {
                        let suffix = if member.count == 1 {
                            String::new()
                        } else {
                            format!("[{index}]")
                        };
                        fields.push(Field {
                            name: format!("{}{suffix}.{}", member.name, nested.name),
                            byte_offset: cursor + index * width + nested.byte_offset,
                        });
                    }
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

/// `fieldOffset`.
pub fn field_offset(layout: &GuestLayout, name: &str) -> Result<usize, String> {
    layout
        .fields
        .iter()
        .find(|field| field.name == name)
        .map(|field| field.byte_offset)
        .ok_or_else(|| format!("Unknown {} field {}", layout.id, name))
}

/// `importTableLayout`.
pub fn import_table_layout(kind: &str, names: &[&str]) -> GuestLayout {
    let mut members = vec![
        member("tick_rate", Scalar::Uint32),
        member("frame_time_s", Scalar::Float32),
        member("frame_time_ms", Scalar::Uint32),
    ];
    for name in names {
        members.push(member(name, Scalar::Pointer));
    }
    structure(&format!("{kind}_import_t"), &members)
}

/// `exportTableLayout`. The game table splices five engine fields at
/// index 20 (after `apiversion` plus the first 19 imports).
pub fn export_table_layout(kind: &str, names: &[&str]) -> GuestLayout {
    let mut members = vec![member("apiversion", Scalar::Int32)];
    for name in names {
        members.push(member(name, Scalar::Pointer));
    }
    if kind == "game" {
        let splice: Vec<Member> = vec![
            member("edicts", Scalar::Pointer),
            member("edict_size", Scalar::Uint64),
            member("num_edicts", Scalar::Uint32),
            member("max_edicts", Scalar::Uint32),
            member("server_flags", Scalar::Uint32),
        ];
        members.splice(20..20, splice);
    }
    structure(&format!("{kind}_export_t"), &members)
}

/// `vec2Layout` in `layouts.ts`.
pub fn vec2_layout() -> GuestLayout {
    structure("vec2_t", &[counted_member("xy", Scalar::Float32, 2)])
}

/// `vec3Layout` in `layouts.ts`.
pub fn vec3_layout() -> GuestLayout {
    structure("vec3_t", &[counted_member("xyz", Scalar::Float32, 3)])
}

/// `planeLayout` in `layouts.ts`.
pub fn plane_layout() -> GuestLayout {
    structure(
        "cplane_t",
        &[
            counted_member("normal", Scalar::Float32, 3),
            member("dist", Scalar::Float32),
            member("type", Scalar::Uint8),
            member("signbits", Scalar::Uint8),
            counted_member("pad", Scalar::Uint8, 2),
        ],
    )
}

/// `surfaceLayout` in `layouts.ts`.
pub fn surface_layout() -> GuestLayout {
    structure(
        "csurface_t",
        &[
            counted_member("name", Scalar::Uint8, 32),
            member("flags", Scalar::Uint32),
            member("value", Scalar::Int32),
            member("id", Scalar::Uint32),
            counted_member("material", Scalar::Uint8, 16),
        ],
    )
}

/// `traceLayout` in `layouts.ts`.
pub fn trace_layout() -> GuestLayout {
    let plane = plane_layout();
    structure(
        "trace_t",
        &[
            member("allsolid", Scalar::Uint8),
            member("startsolid", Scalar::Uint8),
            member("fraction", Scalar::Float32),
            counted_member("endpos", Scalar::Float32, 3),
            nested_member("plane", plane.clone()),
            member("surface", Scalar::Pointer),
            member("contents", Scalar::Uint32),
            member("ent", Scalar::Pointer),
            nested_member("plane2", plane),
            member("surface2", Scalar::Pointer),
        ],
    )
}

/// `cvarLayout` in `layouts.ts`.
pub fn cvar_layout() -> GuestLayout {
    structure(
        "cvar_t",
        &[
            member("name", Scalar::Pointer),
            member("string", Scalar::Pointer),
            member("latched_string", Scalar::Pointer),
            member("flags", Scalar::Uint32),
            member("modified_count", Scalar::Int32),
            member("value", Scalar::Float32),
            member("next", Scalar::Pointer),
            member("integer", Scalar::Int32),
        ],
    )
}

/// `pmoveStateLayout` in `layouts.ts`.
pub fn pmove_state_layout() -> GuestLayout {
    structure(
        "pmove_state_t",
        &[
            member("pm_type", Scalar::Int32),
            counted_member("origin", Scalar::Float32, 3),
            counted_member("velocity", Scalar::Float32, 3),
            member("pm_flags", Scalar::Uint16),
            member("pm_time", Scalar::Uint16),
            member("gravity", Scalar::Int16),
            counted_member("delta_angles", Scalar::Float32, 3),
            member("viewheight", Scalar::Int8),
        ],
    )
}

/// `usercmdLayout` in `layouts.ts`.
pub fn usercmd_layout() -> GuestLayout {
    structure(
        "usercmd_t",
        &[
            member("msec", Scalar::Uint8),
            member("buttons", Scalar::Uint8),
            counted_member("angles", Scalar::Float32, 3),
            member("forwardmove", Scalar::Float32),
            member("sidemove", Scalar::Float32),
            member("server_frame", Scalar::Uint32),
        ],
    )
}

/// `touchListLayout` in `layouts.ts`.
pub fn touch_list_layout() -> GuestLayout {
    structure(
        "touch_list_t",
        &[
            member("num", Scalar::Uint32),
            nested_counted("touches", trace_layout(), 32),
        ],
    )
}

/// `pmoveLayout` in `layouts.ts`.
pub fn pmove_layout() -> GuestLayout {
    let plane = plane_layout();
    structure(
        "pmove_t",
        &[
            nested_member("s", pmove_state_layout()),
            nested_member("cmd", usercmd_layout()),
            member("snapinitial", Scalar::Uint8),
            nested_member("touch", touch_list_layout()),
            counted_member("viewangles", Scalar::Float32, 3),
            counted_member("mins", Scalar::Float32, 3),
            counted_member("maxs", Scalar::Float32, 3),
            member("groundentity", Scalar::Pointer),
            nested_member("groundplane", plane),
            member("watertype", Scalar::Uint32),
            member("waterlevel", Scalar::Uint8),
            member("player", Scalar::Pointer),
            member("trace", Scalar::Pointer),
            member("clip", Scalar::Pointer),
            member("pointcontents", Scalar::Pointer),
            counted_member("viewoffset", Scalar::Float32, 3),
            counted_member("screen_blend", Scalar::Float32, 4),
            member("rdflags", Scalar::Uint8),
            member("jump_sound", Scalar::Uint8),
            member("step_clip", Scalar::Uint8),
            member("impact_delta", Scalar::Float32),
        ],
    )
}

/// `entityStateLayout` in `layouts.ts`.
pub fn entity_state_layout() -> GuestLayout {
    structure(
        "entity_state_t",
        &[
            member("number", Scalar::Uint32),
            counted_member("origin", Scalar::Float32, 3),
            counted_member("angles", Scalar::Float32, 3),
            counted_member("old_origin", Scalar::Float32, 3),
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
            nested_member("pmove", pmove_state_layout()),
            counted_member("viewangles", Scalar::Float32, 3),
            counted_member("viewoffset", Scalar::Float32, 3),
            counted_member("kick_angles", Scalar::Float32, 3),
            counted_member("gunangles", Scalar::Float32, 3),
            counted_member("gunoffset", Scalar::Float32, 3),
            member("gunindex", Scalar::Int32),
            member("gunskin", Scalar::Int32),
            member("gunframe", Scalar::Int32),
            member("gunrate", Scalar::Int32),
            counted_member("screen_blend", Scalar::Float32, 4),
            counted_member("damage_blend", Scalar::Float32, 4),
            member("fov", Scalar::Float32),
            member("rdflags", Scalar::Uint8),
            counted_member("stats", Scalar::Int16, 64),
            member("team_id", Scalar::Uint8),
        ],
    )
}

/// `clientLayout` in `layouts.ts`.
pub fn client_layout() -> GuestLayout {
    structure(
        "gclient_shared_t",
        &[nested_member("ps", player_state_layout()), member("ping", Scalar::Int32)],
    )
}

/// `heightFogLayout` in `layouts.ts`.
pub fn height_fog_layout() -> GuestLayout {
    structure(
        "height_fog_t",
        &[
            counted_member("start", Scalar::Float32, 4),
            counted_member("end", Scalar::Float32, 4),
            member("falloff", Scalar::Float32),
            member("density", Scalar::Float32),
        ],
    )
}

/// `persistentClientLayout` in `layouts.ts`.
pub fn persistent_client_layout() -> GuestLayout {
    structure(
        "client_persistant_t",
        &[
            counted_member("userinfo", Scalar::Uint8, 2048),
            counted_member("social_id", Scalar::Uint8, 256),
            counted_member("netname", Scalar::Uint8, 32),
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
            counted_member("inventory", Scalar::Int32, 82),
            counted_member("max_ammo", Scalar::Int16, 12),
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
            counted_member("wanted_fog", Scalar::Float32, 5),
            nested_member("wanted_heightfog", height_fog_layout()),
            member("fog_transition_time", Scalar::Int64),
            member("megahealth_time", Scalar::Int64),
            member("lives", Scalar::Int32),
            member("n64_crouch_warn_times", Scalar::Uint8),
            member("n64_crouch_warning", Scalar::Int64),
        ],
    )
}

/// `privateClientPrefixLayout` in `layouts.ts`.
pub fn private_client_prefix_layout() -> GuestLayout {
    structure(
        "gclient_t_private_prefix",
        &[
            nested_member("shared", client_layout()),
            nested_member("pers", persistent_client_layout()),
        ],
    )
}

/// `respawnClientLayout` in `layouts.ts`.
pub fn respawn_client_layout() -> GuestLayout {
    structure(
        "client_respawn_t",
        &[
            nested_member("coop_respawn", persistent_client_layout()),
            member("entertime", Scalar::Int64),
            member("score", Scalar::Int32),
            counted_member("cmd_angles", Scalar::Float32, 3),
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

fn damage_indicator_layout() -> GuestLayout {
    structure(
        "damage_indicator_t",
        &[
            counted_member("from", Scalar::Float32, 3),
            member("health", Scalar::Int32),
            member("armor", Scalar::Int32),
            member("power", Scalar::Int32),
        ],
    )
}

fn kick_layout() -> GuestLayout {
    structure(
        "gclient_t_kick",
        &[
            counted_member("angles", Scalar::Float32, 3),
            counted_member("origin", Scalar::Float32, 3),
            member("time", Scalar::Int64),
            member("total", Scalar::Int64),
        ],
    )
}

/// `privateClientLayout` in `layouts.ts` (`gclient_t`).
pub fn private_client_layout() -> GuestLayout {
    let fog = height_fog_layout();
    structure(
        "gclient_t",
        &[
            nested_member("shared", client_layout()),
            nested_member("pers", persistent_client_layout()),
            nested_member("resp", respawn_client_layout()),
            nested_member("old_pmove", pmove_state_layout()),
            member("showscores", Scalar::Uint8),
            member("showeou", Scalar::Uint8),
            member("showinventory", Scalar::Uint8),
            member("showhelp", Scalar::Uint8),
            member("buttons", Scalar::Uint8),
            member("oldbuttons", Scalar::Uint8),
            member("latched_buttons", Scalar::Uint8),
            nested_member("cmd", usercmd_layout()),
            member("weapon_fire_finished", Scalar::Int64),
            member("weapon_think_time", Scalar::Int64),
            member("weapon_fire_buffered", Scalar::Uint8),
            member("weapon_thunk", Scalar::Uint8),
            member("newweapon", Scalar::Pointer),
            member("damage_armor", Scalar::Int32),
            member("damage_parmor", Scalar::Int32),
            member("damage_blood", Scalar::Int32),
            member("damage_knockback", Scalar::Int32),
            counted_member("damage_from", Scalar::Float32, 3),
            nested_counted("damage_indicators", damage_indicator_layout(), 4),
            member("num_damage_indicators", Scalar::Uint8),
            member("killer_yaw", Scalar::Float32),
            member("weaponstate", Scalar::Int32),
            nested_member("kick", kick_layout()),
            member("quake_time", Scalar::Int64),
            counted_member("kick_origin", Scalar::Float32, 3),
            member("v_dmg_roll", Scalar::Float32),
            member("v_dmg_pitch", Scalar::Float32),
            member("v_dmg_time", Scalar::Int64),
            member("fall_time", Scalar::Int64),
            member("fall_value", Scalar::Float32),
            member("damage_alpha", Scalar::Float32),
            member("bonus_alpha", Scalar::Float32),
            counted_member("damage_blend", Scalar::Float32, 3),
            counted_member("v_angle", Scalar::Float32, 3),
            counted_member("v_forward", Scalar::Float32, 3),
            member("bobtime", Scalar::Float32),
            counted_member("oldviewangles", Scalar::Float32, 3),
            counted_member("oldvelocity", Scalar::Float32, 3),
            member("oldgroundentity", Scalar::Pointer),
            member("flash_time", Scalar::Int64),
            member("next_drown_time", Scalar::Int64),
            member("old_waterlevel", Scalar::Uint8),
            member("breather_sound", Scalar::Int32),
            member("machinegun_shots", Scalar::Int32),
            member("anim_end", Scalar::Int32),
            member("anim_priority", Scalar::Int32),
            member("anim_duck", Scalar::Uint8),
            member("anim_run", Scalar::Uint8),
            member("anim_time", Scalar::Int64),
            member("quad_time", Scalar::Int64),
            member("invincible_time", Scalar::Int64),
            member("breather_time", Scalar::Int64),
            member("enviro_time", Scalar::Int64),
            member("invisible_time", Scalar::Int64),
            member("grenade_blew_up", Scalar::Uint8),
            member("grenade_time", Scalar::Int64),
            member("grenade_finished_time", Scalar::Int64),
            member("quadfire_time", Scalar::Int64),
            member("silencer_shots", Scalar::Int32),
            member("weapon_sound", Scalar::Int32),
            member("pickup_msg_time", Scalar::Int64),
            member("flood_locktill", Scalar::Int64),
            counted_member("flood_when", Scalar::Int64, 10),
            member("flood_whenhead", Scalar::Int32),
            member("respawn_time", Scalar::Int64),
            member("chase_target", Scalar::Pointer),
            member("update_chase", Scalar::Uint8),
            member("double_time", Scalar::Int64),
            member("ir_time", Scalar::Int64),
            member("nuke_time", Scalar::Int64),
            member("tracker_pain_time", Scalar::Int64),
            member("owned_sphere", Scalar::Pointer),
            member("empty_click_sound", Scalar::Int64),
            member("inmenu", Scalar::Uint8),
            member("menu", Scalar::Pointer),
            member("menutime", Scalar::Int64),
            member("menudirty", Scalar::Uint8),
            member("ctf_grapple", Scalar::Pointer),
            member("ctf_grapplestate", Scalar::Int32),
            member("ctf_grapplereleasetime", Scalar::Int64),
            member("ctf_regentime", Scalar::Int64),
            member("ctf_techsndtime", Scalar::Int64),
            member("ctf_lasttechmsg", Scalar::Int64),
            member("trail_head", Scalar::Pointer),
            member("trail_tail", Scalar::Pointer),
            member("no_weapon_chains", Scalar::Uint8),
            member("landmark_free_fall", Scalar::Uint8),
            member("landmark_name", Scalar::Pointer),
            counted_member("landmark_rel_pos", Scalar::Float32, 3),
            member("landmark_noise_time", Scalar::Int64),
            member("invisibility_fade_time", Scalar::Int64),
            member("chase_msg_time", Scalar::Int64),
            member("menu_sign", Scalar::Int32),
            counted_member("last_ladder_pos", Scalar::Float32, 3),
            member("last_ladder_sound", Scalar::Int64),
            member("coop_respawn_state", Scalar::Int32),
            member("last_damage_time", Scalar::Int64),
            member("sight_entity", Scalar::Pointer),
            member("sight_entity_time", Scalar::Int64),
            member("sound_entity", Scalar::Pointer),
            member("sound_entity_time", Scalar::Int64),
            member("sound2_entity", Scalar::Pointer),
            member("sound2_entity_time", Scalar::Int64),
            member("num_lag_origins", Scalar::Uint8),
            member("next_lag_origin", Scalar::Uint8),
            member("is_lag_compensated", Scalar::Uint8),
            counted_member("lag_restore_origin", Scalar::Float32, 3),
            counted_member("slow_view_angles", Scalar::Float32, 3),
            member("slow_view_angle_time", Scalar::Int64),
            member("help_draw_points", Scalar::Uint8),
            member("help_draw_index", Scalar::Uint64),
            member("help_draw_count", Scalar::Uint64),
            member("help_draw_time", Scalar::Int64),
            member("step_frame", Scalar::Uint32),
            member("help_poi_image", Scalar::Int32),
            counted_member("help_poi_location", Scalar::Float32, 3),
            member("awaiting_respawn", Scalar::Uint8),
            member("respawn_timeout", Scalar::Int64),
            counted_member("fog", Scalar::Float32, 5),
            nested_member("heightfog", fog),
            member("last_attacker_time", Scalar::Int64),
            member("last_firing_time", Scalar::Int64),
        ],
    )
}

/// `armorInfoLayout` in `layouts.ts`.
pub fn armor_info_layout() -> GuestLayout {
    structure(
        "armorInfo_t",
        &[member("item_id", Scalar::Int32), member("max_count", Scalar::Int32)],
    )
}

/// `serverEntityLayout` in `layouts.ts`.
pub fn server_entity_layout() -> GuestLayout {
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
            member("waterlevel", Scalar::Uint8),
            counted_member("viewangles", Scalar::Float32, 3),
            counted_member("viewforward", Scalar::Float32, 3),
            counted_member("velocity", Scalar::Float32, 3),
            counted_member("start_origin", Scalar::Float32, 3),
            counted_member("end_origin", Scalar::Float32, 3),
            member("enemy", Scalar::Pointer),
            member("ground_entity", Scalar::Pointer),
            member("classname", Scalar::Pointer),
            member("targetname", Scalar::Pointer),
            counted_member("netname", Scalar::Uint8, 32),
            counted_member("inventory", Scalar::Int32, 256),
            nested_counted("armor_info", armor_info_layout(), 3),
        ],
    )
}

/// `edictLayout` in `layouts.ts`.
pub fn edict_layout() -> GuestLayout {
    structure(
        "edict_shared_t",
        &[
            nested_member("s", entity_state_layout()),
            member("client", Scalar::Pointer),
            nested_member("sv", server_entity_layout()),
            member("inuse", Scalar::Uint8),
            member("linked", Scalar::Uint8),
            member("linkcount", Scalar::Int32),
            member("areanum", Scalar::Int32),
            member("areanum2", Scalar::Int32),
            member("svflags", Scalar::Uint32),
            counted_member("mins", Scalar::Float32, 3),
            counted_member("maxs", Scalar::Float32, 3),
            counted_member("absmin", Scalar::Float32, 3),
            counted_member("absmax", Scalar::Float32, 3),
            counted_member("size", Scalar::Float32, 3),
            member("solid", Scalar::Uint8),
            member("clipmask", Scalar::Uint32),
            member("owner", Scalar::Pointer),
        ],
    )
}

fn save_function_layout() -> GuestLayout {
    structure(
        "save_data_t",
        &[member("value", Scalar::Pointer), member("list", Scalar::Pointer)],
    )
}

/// `privateEdictPrefixLayout` in `layouts.ts` (`edict_t_private_prefix`).
pub fn private_edict_prefix_layout() -> GuestLayout {
    let save = save_function_layout();
    structure(
        "edict_t_private_prefix",
        &[
            nested_member("shared", edict_layout()),
            member("spawn_count", Scalar::Int32),
            member("movetype", Scalar::Int32),
            member("flags", Scalar::Uint64),
            member("model", Scalar::Pointer),
            member("freetime", Scalar::Int64),
            member("message", Scalar::Pointer),
            member("classname", Scalar::Pointer),
            member("spawnflags", Scalar::Uint32),
            member("timestamp", Scalar::Int64),
            member("angle", Scalar::Float32),
            member("target", Scalar::Pointer),
            member("targetname", Scalar::Pointer),
            member("killtarget", Scalar::Pointer),
            member("team", Scalar::Pointer),
            member("pathtarget", Scalar::Pointer),
            member("deathtarget", Scalar::Pointer),
            member("healthtarget", Scalar::Pointer),
            member("itemtarget", Scalar::Pointer),
            member("combattarget", Scalar::Pointer),
            member("target_ent", Scalar::Pointer),
            member("speed", Scalar::Float32),
            member("accel", Scalar::Float32),
            member("decel", Scalar::Float32),
            counted_member("movedir", Scalar::Float32, 3),
            counted_member("pos1", Scalar::Float32, 3),
            counted_member("pos2", Scalar::Float32, 3),
            counted_member("pos3", Scalar::Float32, 3),
            counted_member("velocity", Scalar::Float32, 3),
            counted_member("avelocity", Scalar::Float32, 3),
            member("mass", Scalar::Int32),
            member("air_finished", Scalar::Int64),
            member("gravity", Scalar::Float32),
            member("goalentity", Scalar::Pointer),
            member("movetarget", Scalar::Pointer),
            member("yaw_speed", Scalar::Float32),
            member("ideal_yaw", Scalar::Float32),
            member("nextthink", Scalar::Int64),
            nested_member("prethink", save.clone()),
            nested_member("postthink", save.clone()),
            nested_member("think", save.clone()),
            nested_member("touch", save.clone()),
            nested_member("use", save.clone()),
            nested_member("pain", save.clone()),
            nested_member("die", save),
            member("touch_debounce_time", Scalar::Int64),
            member("pain_debounce_time", Scalar::Int64),
            member("damage_debounce_time", Scalar::Int64),
            member("fly_sound_debounce_time", Scalar::Int64),
            member("last_move_time", Scalar::Int64),
            member("health", Scalar::Int32),
            member("max_health", Scalar::Int32),
            member("gib_health", Scalar::Int32),
            member("show_hostile", Scalar::Int64),
            member("powerarmor_time", Scalar::Int64),
            member("map", Scalar::Pointer),
            member("viewheight", Scalar::Int32),
            member("deadflag", Scalar::Uint8),
            member("takedamage", Scalar::Uint8),
            member("dmg", Scalar::Int32),
            member("radius_dmg", Scalar::Int32),
            member("dmg_radius", Scalar::Float32),
            member("sounds", Scalar::Int32),
            member("count", Scalar::Int32),
            member("chain", Scalar::Pointer),
            member("enemy", Scalar::Pointer),
            member("oldenemy", Scalar::Pointer),
            member("activator", Scalar::Pointer),
            member("groundentity", Scalar::Pointer),
            member("groundentity_linkcount", Scalar::Int32),
        ],
    )
}

/// `rectangleLayout` in `layouts.ts` (`vrect_t`).
pub fn rectangle_layout() -> GuestLayout {
    structure(
        "vrect_t",
        &[
            member("x", Scalar::Int32),
            member("y", Scalar::Int32),
            member("width", Scalar::Int32),
            member("height", Scalar::Int32),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alignment_pads_fields() {
        // int32 then pointer: the pointer aligns to 8, leaving 4 pad bytes
        let layout = structure("test", &[
            member("a", Scalar::Int32),
            member("p", Scalar::Pointer),
        ]);
        assert_eq!(field_offset(&layout, "a").unwrap(), 0);
        assert_eq!(field_offset(&layout, "p").unwrap(), 8);
        assert_eq!(layout.byte_length, 16);
        assert!(field_offset(&layout, "missing").is_err());
    }

    #[test]
    fn import_table_is_header_then_pointers() {
        let layout = import_table_layout("game", &["Broadcast_Print", "Com_Print"]);
        assert_eq!(layout.id, "q2-rerelease-x64:game_import_t");
        assert_eq!(field_offset(&layout, "Broadcast_Print").unwrap(), 16);
        assert_eq!(field_offset(&layout, "Com_Print").unwrap(), 24);
    }

    #[test]
    fn game_export_splices_engine_fields() {
        let names: Vec<String> = (0..25).map(|index| format!("fn{index}")).collect();
        let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let game = export_table_layout("game", &name_refs);
        // apiversion(4) rounds up to fn0 at 8; engine fields splice at index 20
        assert_eq!(field_offset(&game, "fn18").unwrap(), 8 + 18 * 8);
        assert_eq!(field_offset(&game, "edicts").unwrap(), 8 + 19 * 8);
        assert_eq!(field_offset(&game, "num_edicts").unwrap(), 8 + 20 * 8 + 8);
        let cgame = export_table_layout("cgame", &name_refs);
        assert!(field_offset(&cgame, "edicts").is_err());
        assert_eq!(field_offset(&cgame, "fn19").unwrap(), 8 + 19 * 8);
    }

    #[test]
    fn counted_members_layout_like_source() {
        let layout = structure("vec2_t", &[counted_member("xy", Scalar::Float32, 2)]);
        assert_eq!(layout.byte_length, 8);
        assert_eq!(field_offset(&layout, "xy").unwrap(), 0);
    }
}
