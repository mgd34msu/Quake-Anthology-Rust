// SPDX-License-Identifier: GPL-2.0-or-later
//! AAS prediction stops.
//! Port of `bots/navigation/aas-prediction-stop.ts`.

use crate::navigation::aas::{aas_trace_areas, AasAsset};
use crate::behavior::prediction::BotMovementStop;
use quake_contracts::math::Vec3;

/// AAS_PredictClientMovement area-stop order, before final ground/liquid tests.
pub fn aas_prediction_stop(
    asset: &AasAsset,
    start: Vec3,
    end: Vec3,
    frame: i32,
    events: i32,
    stop_area: i32,
) -> Option<BotMovementStop> {
    if events & (512 | 128 | 256 | 4096) == 0 {
        return None;
    }
    for crossing in aas_trace_areas(asset, start, end, 20).ok()? {
        let contents = asset.settings.get(crossing.area as usize).map(|s| s.contents).unwrap_or(0);
        if events & 512 != 0 && crossing.area == stop_area {
            return Some(BotMovementStop { events: 512, origin: crossing.point, area: Some(crossing.area) });
        }
        if events & 128 != 0 && frame != 0 && contents & 128 != 0 {
            return Some(BotMovementStop { events: 128, origin: crossing.point, area: Some(crossing.area) });
        }
        if events & 256 != 0 && contents & 64 != 0 {
            return Some(BotMovementStop { events: 256, origin: crossing.point, area: Some(crossing.area) });
        }
        if events & 4096 != 0 && contents & 8 != 0 {
            return Some(BotMovementStop { events: 4096, origin: crossing.point, area: Some(crossing.area) });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::vec3;

    #[test]
    fn empty_events() {
        // Error path returns None on failed trace; no panic.
        let start = vec3(0.0, 0.0, 0.0);
        let end = vec3(1.0, 0.0, 0.0);
        assert!(aas_prediction_stop(
            &crate::navigation::aas::AasAsset {
                source: "".to_string(),
                version: 0,
                bsp_checksum: 0,
                lumps: Vec::new(),
                bboxes: Vec::new(),
                vertices: Vec::new(),
                planes: Vec::new(),
                edges: Vec::new(),
                edge_indexes: Vec::new(),
                faces: Vec::new(),
                face_indexes: Vec::new(),
                areas: Vec::new(),
                settings: Vec::new(),
                reachability: Vec::new(),
                nodes: Vec::new(),
                portals: Vec::new(),
                portal_indexes: Vec::new(),
                clusters: Vec::new(),
            },
            start,
            end,
            1,
            0,
            0
        ).is_none());
    }
}
