// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease import/export table layouts.
//! Pure core of `src/compat/q2/rerelease/layouts.ts` (`structure`,
//! `importTableLayout`, `exportTableLayout`, `fieldOffset`):
//! field alignment, padding, and the game export table splice.

/// Scalar storage tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    Uint8,
    Int8,
    Uint32,
    Int32,
    Uint64,
    Int64,
    Float32,
    Pointer,
}

fn size_of(storage: Scalar) -> usize {
    match storage {
        Scalar::Uint8 | Scalar::Int8 => 1,
        Scalar::Uint32 | Scalar::Int32 | Scalar::Float32 => 4,
        Scalar::Uint64 | Scalar::Int64 | Scalar::Pointer => 8,
    }
}

/// Layout member.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub name: String,
    pub storage: Scalar,
    pub count: usize,
    pub packed: bool,
}

fn member(name: &str, storage: Scalar) -> Member {
    Member { name: name.to_string(), storage, count: 1, packed: false }
}

fn counted_member(name: &str, storage: Scalar, count: usize) -> Member {
    Member { name: name.to_string(), storage, count, packed: false }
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
    let mut fields = Vec::with_capacity(members.len());
    for member in members {
        let size = size_of(member.storage);
        let member_alignment = if member.packed { 1 } else { size };
        alignment = alignment.max(member_alignment);
        cursor = ((cursor + member_alignment - 1) / member_alignment) * member_alignment;
        fields.push(Field { name: member.name.clone(), byte_offset: cursor });
        cursor += size * member.count;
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
