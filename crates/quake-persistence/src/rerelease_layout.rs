// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows-x64 struct layout builder.
//! Port of `structure`/member/size/fieldOffset in
//! `compat/q2/rerelease/layouts.ts` (Windows x64 default packing).

use crate::execution::GuestLayout;

/// One layout member: a scalar storage or a nested layout.
#[derive(Clone, Debug, PartialEq)]
pub enum LayoutMemberType {
    Storage(String),
    Layout(GuestLayout),
}

/// One layout member.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutMember {
    pub name: String,
    pub typ: LayoutMemberType,
    pub count: i64,
}

/// `member` in `compat/q2/rerelease/layouts.ts`.
pub fn member(name: &str, typ: LayoutMemberType) -> LayoutMember {
    LayoutMember {
        name: name.to_owned(),
        typ,
        count: 1,
    }
}

/// `member` with a repeat count.
pub fn member_n(name: &str, typ: LayoutMemberType, count: i64) -> LayoutMember {
    LayoutMember {
        name: name.to_owned(),
        typ,
        count,
    }
}

/// `size` in `compat/q2/rerelease/layouts.ts`.
pub fn storage_size(storage: &str) -> i64 {
    match storage {
        "int8" | "uint8" => 1,
        "int16" | "uint16" => 2,
        "int32" | "uint32" | "float32" => 4,
        _ => 8,
    }
}

/// `structure` in `compat/q2/rerelease/layouts.ts`: pack members
/// with natural alignment; nested layouts flatten with dotted names.
pub fn structure(name: &str, members: &[LayoutMember], id_prefix: &str) -> GuestLayout {
    let mut fields = Vec::new();
    let mut cursor = 0i64;
    let mut alignment = 1i64;
    for member in members {
        let (width, align) = match &member.typ {
            LayoutMemberType::Storage(storage) => {
                let width = storage_size(storage);
                (width, width)
            }
            LayoutMemberType::Layout(layout) => (layout.byte_length, layout.alignment),
        };
        alignment = alignment.max(align);
        cursor = ((cursor + align - 1) / align) * align;
        match &member.typ {
            LayoutMemberType::Storage(storage) => fields.push(crate::execution::GuestLayoutField {
                name: member.name.clone(),
                byte_offset: cursor,
                storage: storage.clone(),
                count: member.count,
            }),
            LayoutMemberType::Layout(layout) => {
                for i in 0..member.count {
                    for nested in &layout.fields {
                        let suffix = if member.count == 1 {
                            String::new()
                        } else {
                            format!("[{i}]")
                        };
                        fields.push(crate::execution::GuestLayoutField {
                            name: format!("{}{}.{}", member.name, suffix, nested.name),
                            byte_offset: cursor + i * width + nested.byte_offset,
                            storage: nested.storage.clone(),
                            count: nested.count,
                        });
                    }
                }
            }
        }
        cursor += width * member.count;
    }
    GuestLayout {
        id: format!("{id_prefix}:{name}"),
        byte_length: ((cursor + alignment - 1) / alignment) * alignment,
        alignment,
        pointer_bytes: 8,
        byte_order: "little-endian".to_owned(),
        fields,
    }
}

/// `fieldOffset` in `compat/q2/rerelease/layouts.ts`.
pub fn field_offset(layout: &GuestLayout, name: &str) -> Result<i64, String> {
    layout
        .fields
        .iter()
        .find(|field| field.name == name)
        .map(|field| field.byte_offset)
        .ok_or_else(|| format!("Unknown {} field {name}", layout.id))
}

fn m(name: &str, storage: &str) -> LayoutMember {
    member(name, LayoutMemberType::Storage(storage.to_owned()))
}

/// `gclient_shared_t` head (`clientLayout` in
/// `compat/q2/rerelease/layouts.ts`).
pub fn client_shared_layout() -> GuestLayout {
    structure(
        "gclient_shared_t",
        &[
            m("ps.playerstate", "float32"),
            m("ps.pmove_pm_type", "uint32"),
            m("ps.pmove_pm_flags", "uint32"),
            m("ping", "int32"),
        ],
        "q2-rerelease-x64",
    )
}

/// `edict_shared_t` head (`edictLayout`).
pub fn edict_shared_layout() -> GuestLayout {
    structure(
        "edict_shared_t",
        &[
            m("isFree", "uint32"),
            m("entity", "pointer"),
            m("offset", "uint32"),
        ],
        "q2-rerelease-x64",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packing() {
        let layout = structure(
            "t",
            &[
                m("a", "uint8"),
                m("b", "uint32"),
                m("c", "uint8"),
            ],
            "prefix",
        );
        assert_eq!(layout.fields[0].byte_offset, 0);
        assert_eq!(layout.fields[1].byte_offset, 4);
        assert_eq!(layout.fields[2].byte_offset, 8);
        assert_eq!(layout.alignment, 4);
        assert_eq!(layout.byte_length, 12);
    }

    #[test]
    fn nested_flattens() {
        let inner = structure("inner", &[m("x", "uint32")], "p");
        let outer = structure(
            "outer",
            &[member("in", LayoutMemberType::Layout(inner)), m("y", "uint8")],
            "p",
        );
        assert_eq!(outer.fields[0].name, "in.x");
        assert_eq!(field_offset(&outer, "in.x"), Ok(0));
        assert!(field_offset(&outer, "nope").is_err());
    }

    #[test]
    fn shared_heads() {
        assert_eq!(client_shared_layout().id, "q2-rerelease-x64:gclient_shared_t");
        assert_eq!(edict_shared_layout().alignment, 8);
    }
}
