// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle tests for the source tessellation port.

use super::*;
#[path = "tests/source_goldens.rs"]
mod source_goldens;

struct Recorder {
    events: Vec<String>,
}

impl SourceStripEmitter for Recorder {
    fn begin(&mut self) {
        self.events.push("begin".to_string());
    }
    fn element(&mut self, index: i64) {
        self.events.push(format!("e{index}"));
    }
    fn end(&mut self) {
        self.events.push("end".to_string());
    }
}

fn emit_text(indices: &[i64]) -> String {
    let mut recorder = Recorder { events: Vec::new() };
    match emit_source_triangle_strips(indices, &mut recorder) {
        Ok(()) => recorder.events.join(";"),
        Err(error) => format!("RangeError:{error}"),
    }
}

#[test]
fn source_oracle() {
    let observed: Vec<(String, String)> = vec![
        (
            "mode-0-f".into(),
            source_primitive_mode(0, false).to_string(),
        ),
        (
            "mode-0-t".into(),
            source_primitive_mode(0, true).to_string(),
        ),
        ("mode-1".into(), source_primitive_mode(1, false).to_string()),
        ("mode-2".into(), source_primitive_mode(2, true).to_string()),
        ("mode-3".into(), source_primitive_mode(3, false).to_string()),
        ("mode-4".into(), source_primitive_mode(4, false).to_string()),
        (
            "mode-neg".into(),
            source_primitive_mode(-1, true).to_string(),
        ),
        ("strips-empty".into(), emit_text(&[])),
        ("strips-one".into(), emit_text(&[1, 2, 3])),
        ("strips-two".into(), emit_text(&[1, 2, 3, 4, 5, 6])),
        (
            "strips-cont".into(),
            emit_text(&[1, 2, 3, 3, 2, 4, 4, 2, 5]),
        ),
        ("strips-break".into(), emit_text(&[1, 2, 3, 7, 8, 9])),
        ("strips-badlen".into(), emit_text(&[1, 2])),
        (
            "strips-cont2".into(),
            emit_text(&[10, 20, 30, 30, 20, 40, 40, 20, 50, 50, 20, 60]),
        ),
    ];
    assert_eq!(observed.len(), source_goldens::OBS.len());
    for (actual, expected) in observed.iter().zip(source_goldens::OBS.iter()) {
        assert_eq!(actual.0, expected.0);
        assert_eq!(actual.1, expected.1, "observation {}", expected.0);
    }
}
