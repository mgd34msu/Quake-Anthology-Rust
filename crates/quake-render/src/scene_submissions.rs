// SPDX-License-Identifier: GPL-2.0-or-later
//! Scene submissions.
//! Port of `src/render/scene/submissions.ts` (order subset).

/// Scene group order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneGroupOrder {
    Sky,
    Opaque,
    Translucent,
}

/// `SequencePhase`.
pub fn phase_order(phase: &str) -> Option<SceneGroupOrder> {
    match phase {
        "sky" => Some(SceneGroupOrder::Sky),
        "opaque" => Some(SceneGroupOrder::Opaque),
        "translucent" => Some(SceneGroupOrder::Translucent),
        _ => None,
    }
}

/// Reserve a source entity range: count must be positive.
pub fn reserve_entity_range(count: usize) -> Result<usize, String> {
    if count == 0 {
        Err("Reserved entity range must be non-empty".to_string())
    } else {
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phases_and_ranges() {
        assert_eq!(phase_order("sky"), Some(SceneGroupOrder::Sky));
        assert_eq!(phase_order("opaque"), Some(SceneGroupOrder::Opaque));
        assert_eq!(phase_order("unknown"), None);
        assert!(reserve_entity_range(0).is_err());
        assert_eq!(reserve_entity_range(4).unwrap(), 4);
    }
}
