// SPDX-License-Identifier: GPL-2.0-or-later
//! Source tessellation emission (port of `src/render/cpu/source.ts`,
//! translated from id Software's renderer/tr_shade.c R_DrawElements /
//! R_DrawStripElements).

/// `SourcePrimitiveMode` in `render/cpu/source.ts`.
pub type SourcePrimitiveMode = &'static str;

/// `sourcePrimitiveMode` in `render/cpu/source.ts`.
pub fn source_primitive_mode(requested: i64, compiled_arrays: bool) -> SourcePrimitiveMode {
    match requested {
        0 => {
            if compiled_arrays {
                "elements"
            } else {
                "array-strips"
            }
        }
        1 => "array-strips",
        2 => "elements",
        3 => "discrete-strips",
        _ => "none",
    }
}

/// `SourceStripEmitter` in `render/cpu/source.ts`.
pub trait SourceStripEmitter {
    fn begin(&mut self);
    fn element(&mut self, index: i64);
    fn end(&mut self);
}

/// `emitSourceTriangleStrips` in `render/cpu/source.ts`. Error kind: RangeError.
pub fn emit_source_triangle_strips(
    indices: &[i64],
    emit: &mut impl SourceStripEmitter,
) -> Result<(), String> {
    if indices.is_empty() {
        return Ok(());
    }
    if !indices.len().is_multiple_of(3) {
        return Err("Source triangle strips require complete index triples".to_string());
    }
    let mut last_a = indices[0];
    let mut last_b = indices[1];
    let mut last_c = indices[2];
    emit.begin();
    emit.element(last_a);
    emit.element(last_b);
    emit.element(last_c);
    let mut even = false;
    for chunk in indices.as_chunks::<3>().0.iter().skip(1) {
        let (a, b, c) = (chunk[0], chunk[1], chunk[2]);
        let continues = if even {
            a == last_a && b == last_c
        } else {
            a == last_c && b == last_b
        };
        if continues {
            emit.element(c);
            even = !even;
        } else {
            emit.end();
            emit.begin();
            emit.element(a);
            emit.element(b);
            emit.element(c);
            even = false;
        }
        last_a = a;
        last_b = b;
        last_c = c;
    }
    emit.end();
    Ok(())
}

#[cfg(test)]
mod tests;
