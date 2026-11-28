// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1/Q2 model dispatch (port of `formats/q12-model/index.ts`).
use crate::md2::Q2AliasModel;
use crate::mdl::Q1AliasModel;
use crate::sprite::{Q1SpriteModel, Q2SpriteModel};
use quake_foundation::reader::{BinaryError, BinaryReader};

/// `Q12Model` in `formats/q12-model/index.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q12Model {
    Q1Alias(Q1AliasModel),
    Q2Alias(Q2AliasModel),
    Q1Sprite(Q1SpriteModel),
    Q2Sprite(Q2SpriteModel),
}

/// Decoded model resource: the resolved source plus its parsed model.
#[derive(Clone, Debug, PartialEq)]
pub struct Q12ModelResource {
    pub path: String,
    pub model: Q12Model,
}

/// `decodeQ12ModelResource`: byte-length agreement with the resolved
/// content, then the model dispatch.
pub fn decode_q12_model_resource(
    path: &str,
    byte_length: usize,
    data: &[u8],
) -> Result<Q12ModelResource, BinaryError> {
    if byte_length != data.len() {
        return Err(BinaryError::new(
            path,
            0,
            "Resource byte length differs from resolved content",
        ));
    }
    Ok(Q12ModelResource {
        model: parse_q12_model(data, path)?,
        path: path.to_string(),
    })
}

/// `parseQ12Model` in `formats/q12-model/index.ts`.
pub fn parse_q12_model(data: &[u8], source: &str) -> Result<Q12Model, BinaryError> {
    let magic = BinaryReader::with_source(data, source).fixed_byte_string(4)?;
    match magic.as_str() {
        "IDPO" => crate::mdl::parse_mdl(data, source).map(Q12Model::Q1Alias),
        "IDP2" => crate::md2::parse_md2(data, source).map(Q12Model::Q2Alias),
        "IDSP" => crate::sprite::parse_spr(data, source).map(Q12Model::Q1Sprite),
        "IDS2" => crate::sprite::parse_sp2(data, source).map(Q12Model::Q2Sprite),
        _ => Err(BinaryError::new(
            source,
            0,
            format!("Unknown Q1/Q2 model magic {magic:?}"),
        )),
    }
}
