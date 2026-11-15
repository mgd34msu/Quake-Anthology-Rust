// SPDX-License-Identifier: GPL-2.0-or-later
//! Material evaluation stack (port of `src/materials/`).

pub mod color;
pub mod compile;
pub mod deform;
pub mod dlight;
pub mod evaluate;
pub mod fog;
pub mod geometry;
pub mod legacy;
pub mod lighting;
pub mod material;
pub mod material_finish;
pub mod material_iterator;
pub mod q2_lightgrid;
pub mod q3_lighting;
pub mod sky;
pub mod source_state;
pub mod turbulence;
