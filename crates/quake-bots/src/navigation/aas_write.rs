// SPDX-License-Identifier: GPL-2.0-or-later
//! `AAS_WriteAASFile`, id Software GPL-2.0-or-later; shared
//! immutable asset output. Port of `bots/navigation/aas-write.ts`.

use quake_contracts::math::Vec3;
use quake_foundation::reader::BinaryWriter;

use super::aas::{parse_aas, AasAsset};

fn vector(writer: &mut BinaryWriter, value: Vec3) -> Result<(), String> {
    writer.f32(value.x)?;
    writer.f32(value.y)?;
    writer.f32(value.z)?;
    Ok(())
}

/// Serializes the asset; the written bytes are re-parsed with the
/// same checksum, exactly like the TS source.
pub fn write_aas(world: &AasAsset) -> Result<Vec<u8>, String> {
    let mut lumps: Vec<Vec<u8>> = Vec::new();
    let mut header = BinaryWriter::new(124);
    header.i32(0x53414145)?;
    header.i32(5)?;
    header.i32(world.bsp_checksum)?;
    let mut offset = 124usize;
    let mut write_lump = |records: usize,
                          stride: usize,
                          encode: &dyn Fn(&mut BinaryWriter) -> Result<(), String>|
     -> Result<(), String> {
        let mut writer = BinaryWriter::new(records * stride);
        encode(&mut writer)?;
        let bytes = writer.finish().to_vec();
        header.i32(offset as i32)?;
        header.i32(bytes.len() as i32)?;
        offset += bytes.len();
        lumps.push(bytes);
        Ok(())
    };
    // Pre-size each lump writer by doubling through a throwaway
    // encode pass is unnecessary: BinaryWriter capacity is exact.
    write_lump(world.bboxes.len(), 32, &|writer| -> Result<(), String> {
        for record in &world.bboxes {
            writer.i32(record.presence)?;
            writer.i32(record.flags)?;
            vector(writer, record.bounds.min)?;
            vector(writer, record.bounds.max)?;
        }
        Ok(())
    })?;
    write_lump(world.vertices.len(), 12, &|writer| {
        for record in &world.vertices {
            vector(writer, *record)?;
        }
        Ok(())
    })?;
    write_lump(world.planes.len(), 20, &|writer| {
        for record in &world.planes {
            vector(writer, record.normal)?;
            writer.f32(record.distance)?;
            writer.i32(record.plane_type)?;
        }
        Ok(())
    })?;
    write_lump(world.edges.len(), 8, &|writer| {
        for record in &world.edges {
            writer.i32(record[0])?;
            writer.i32(record[1])?;
        }
        Ok(())
    })?;
    write_lump(world.edge_indexes.len(), 4, &|writer| {
        for &value in &world.edge_indexes {
            writer.i32(value)?;
        }
        Ok(())
    })?;
    write_lump(world.faces.len(), 24, &|writer| {
        for record in &world.faces {
            writer.i32(record.plane)?;
            writer.i32(record.flags)?;
            writer.i32(record.edge_count)?;
            writer.i32(record.first_edge)?;
            writer.i32(record.front_area)?;
            writer.i32(record.back_area)?;
        }
        Ok(())
    })?;
    write_lump(world.face_indexes.len(), 4, &|writer| {
        for &value in &world.face_indexes {
            writer.i32(value)?;
        }
        Ok(())
    })?;
    write_lump(world.areas.len(), 48, &|writer| {
        for record in &world.areas {
            writer.i32(record.number)?;
            writer.i32(record.face_count)?;
            writer.i32(record.first_face)?;
            vector(writer, record.bounds.min)?;
            vector(writer, record.bounds.max)?;
            vector(writer, record.center)?;
        }
        Ok(())
    })?;
    write_lump(world.settings.len(), 28, &|writer| {
        for record in &world.settings {
            writer.i32(record.contents)?;
            writer.i32(record.flags)?;
            writer.i32(record.presence)?;
            writer.i32(record.cluster)?;
            writer.i32(record.cluster_area)?;
            writer.i32(record.reach_count)?;
            writer.i32(record.first_reach)?;
        }
        Ok(())
    })?;
    write_lump(world.reachability.len(), 44, &|writer| {
        for record in &world.reachability {
            writer.i32(record.area)?;
            writer.i32(record.face)?;
            writer.i32(record.edge)?;
            vector(writer, record.start)?;
            vector(writer, record.end)?;
            writer.i32(record.travel_type)?;
            writer.u16(record.travel_time)?;
            writer.u16(record.padding)?;
        }
        Ok(())
    })?;
    write_lump(world.nodes.len(), 12, &|writer| {
        for record in &world.nodes {
            writer.i32(record.plane)?;
            writer.i32(record.children[0])?;
            writer.i32(record.children[1])?;
        }
        Ok(())
    })?;
    write_lump(world.portals.len(), 20, &|writer| {
        for record in &world.portals {
            writer.i32(record.area)?;
            writer.i32(record.front_cluster)?;
            writer.i32(record.back_cluster)?;
            writer.i32(record.cluster_areas[0])?;
            writer.i32(record.cluster_areas[1])?;
        }
        Ok(())
    })?;
    write_lump(world.portal_indexes.len(), 4, &|writer| {
        for &value in &world.portal_indexes {
            writer.i32(value)?;
        }
        Ok(())
    })?;
    write_lump(world.clusters.len(), 16, &|writer| {
        for record in &world.clusters {
            writer.i32(record.area_count)?;
            writer.i32(record.reachability_area_count)?;
            writer.i32(record.portal_count)?;
            writer.i32(record.first_portal)?;
        }
        Ok(())
    })?;
    let mut bytes = header.finish().to_vec();
    for index in 8..bytes.len() {
        let value = bytes[index];
        bytes[index] = value ^ (((index - 8) * 119) & 255) as u8;
    }
    let mut result = BinaryWriter::new(offset);
    result.bytes(&bytes)?;
    for lump in &lumps {
        result.bytes(lump)?;
    }
    let output = result.finish().to_vec();
    parse_aas(&output, &world.source, Some(world.bsp_checksum))?;
    Ok(output)
}

#[cfg(test)]
mod tests;
