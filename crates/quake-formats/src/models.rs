// SPDX-License-Identifier: GPL-2.0-or-later
//! Model headers (MD2/MDL/MD3).
//! Port of `src/formats/q12-model/` + `src/formats/q3-model/` headers.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelKind {
    Md2,
    Mdl,
    Md3,
    Md4,
    Md5,
    Iqm,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelHeader {
    pub kind: ModelKind,
    pub version: u32,
}

pub fn detect_model(data: &[u8]) -> Option<ModelKind> {
    if data.len() >= 16 && &data[0..16] == crate::iqm::IQM_MAGIC {
        return Some(ModelKind::Iqm);
    }
    if data.len() < 4 {
        return None;
    }
    let magic = &data[0..4];
    if magic == b"IDP2" {
        Some(ModelKind::Md2)
    } else if magic == b"IDPO" {
        Some(ModelKind::Mdl)
    } else if magic == b"IDP3" {
        Some(ModelKind::Md3)
    } else if magic == b"IDP4" {
        Some(ModelKind::Md4)
    } else if magic == b"IDP5" {
        Some(ModelKind::Md5)
    } else {
        None
    }
}

pub fn parse_model_header(data: &[u8]) -> Option<ModelHeader> {
    let kind = detect_model(data)?;
    if kind == ModelKind::Iqm {
        if data.len() < 20 {
            return None;
        }
        let version = u32::from_le_bytes([data[16], data[17], data[18], data[19]]);
        return Some(ModelHeader { kind, version });
    }
    if data.len() < 8 {
        return None;
    }
    let version = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    Some(ModelHeader { kind, version })
}
