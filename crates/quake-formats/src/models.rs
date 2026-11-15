// SPDX-License-Identifier: GPL-2.0-or-later
//! Model headers (MD2/MDL/MD3).
//! Port of `src/formats/q12-model/` + `src/formats/q3-model/` headers.

use crate::bsp::BspKind;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelKind {
    Md2,
    Mdl,
    Md3,
    Md4,
    Md5,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelHeader {
    pub kind: ModelKind,
    pub version: u32,
}

pub fn detect_model(data: &[u8]) -> Option<ModelKind> {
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
    if data.len() < 8 {
        return None;
    }
    let version = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    Some(ModelHeader { kind, version })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_md2() {
        let mut bytes = vec![0u8; 8];
        bytes[0..4].copy_from_slice(b"IDP2");
        assert_eq!(parse_model_header(&bytes).unwrap().kind, ModelKind::Md2);
        assert_eq!(parse_model_header(b"junk"), None);
    }
}
