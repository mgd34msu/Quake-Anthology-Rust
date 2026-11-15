// SPDX-License-Identifier: GPL-2.0-or-later
//! `cpu/source.ts` oracle tests: primitive mode table plus the strip
//! emitter trace against Bun output for the real TS implementation.

use crate::cpu_source::{
    emit_source_triangle_strips, source_primitive_mode, SourcePrimitiveMode, SourceStripEmitter,
};

#[derive(Default)]
struct Trace {
    entries: Vec<String>,
}

impl SourceStripEmitter for Trace {
    fn begin(&mut self) {
        self.entries.push("begin".to_string());
    }

    fn element(&mut self, index: u32) {
        self.entries.push(format!("e{index}"));
    }

    fn end(&mut self) {
        self.entries.push("end".to_string());
    }
}

#[test]
fn primitive_mode_table() {
    assert_eq!(
        source_primitive_mode(0, true),
        SourcePrimitiveMode::Elements
    );
    assert_eq!(
        source_primitive_mode(0, false),
        SourcePrimitiveMode::ArrayStrips
    );
    assert_eq!(
        source_primitive_mode(1, true),
        SourcePrimitiveMode::ArrayStrips
    );
    assert_eq!(
        source_primitive_mode(1, false),
        SourcePrimitiveMode::ArrayStrips
    );
    assert_eq!(
        source_primitive_mode(2, true),
        SourcePrimitiveMode::Elements
    );
    assert_eq!(
        source_primitive_mode(2, false),
        SourcePrimitiveMode::Elements
    );
    assert_eq!(
        source_primitive_mode(3, true),
        SourcePrimitiveMode::DiscreteStrips
    );
    assert_eq!(
        source_primitive_mode(3, false),
        SourcePrimitiveMode::DiscreteStrips
    );
    assert_eq!(source_primitive_mode(4, true), SourcePrimitiveMode::None);
    assert_eq!(source_primitive_mode(-1, false), SourcePrimitiveMode::None);
}

#[test]
fn single_triangle() {
    let mut trace = Trace::default();
    emit_source_triangle_strips(&[10, 20, 30], &mut trace).expect("emit");
    assert_eq!(trace.entries, vec!["begin", "e10", "e20", "e30", "end"]);
}

#[test]
fn empty_is_noop() {
    let mut trace = Trace::default();
    emit_source_triangle_strips(&[], &mut trace).expect("emit");
    assert!(trace.entries.is_empty());
}

#[test]
fn strip_continuation_alternates() {
    // Bun oracle (emitSourceTriangleStrips): continuation checks
    // a==lastC && b==lastB (odd) then a==lastA && b==lastC (even).
    let mut trace = Trace::default();
    emit_source_triangle_strips(&[0, 1, 2, 2, 1, 4], &mut trace).expect("emit");
    assert_eq!(trace.entries, vec!["begin", "e0", "e1", "e2", "e4", "end"]);
    let mut trace = Trace::default();
    emit_source_triangle_strips(&[0, 1, 2, 2, 1, 4, 2, 4, 5], &mut trace).expect("emit");
    assert_eq!(
        trace.entries,
        vec!["begin", "e0", "e1", "e2", "e4", "e5", "end"]
    );
    // Oracle: [2,3,4] shares only a; b differs from lastB → restart.
    let mut trace = Trace::default();
    emit_source_triangle_strips(&[0, 1, 2, 2, 3, 4], &mut trace).expect("emit");
    assert_eq!(
        trace.entries,
        vec!["begin", "e0", "e1", "e2", "end", "begin", "e2", "e3", "e4", "end"]
    );
}

#[test]
fn strip_break_restarts() {
    let mut trace = Trace::default();
    emit_source_triangle_strips(&[0, 1, 2, 9, 8, 7], &mut trace).expect("emit");
    assert_eq!(
        trace.entries,
        vec!["begin", "e0", "e1", "e2", "end", "begin", "e9", "e8", "e7", "end"]
    );
}

#[test]
fn incomplete_triple_errors() {
    let mut trace = Trace::default();
    assert_eq!(
        emit_source_triangle_strips(&[0, 1], &mut trace),
        Err("Source triangle strips require complete index triples".to_string())
    );
    assert!(trace.entries.is_empty(), "nothing emitted before the error");
    assert_eq!(
        emit_source_triangle_strips(&[0, 1, 2, 3], &mut trace),
        Err("Source triangle strips require complete index triples".to_string())
    );
}
