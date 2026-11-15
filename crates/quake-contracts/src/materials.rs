// SPDX-License-Identifier: GPL-2.0-or-later
//! Material surface contracts (minimal).
//! Port of `q1SurfaceKind` from `src/materials/legacy.ts`.

/// `Q1Material["surface"]` in `src/materials/legacy.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Q1SurfaceKind {
    #[default]
    Ordinary,
    Sky,
    Water,
    Lava,
    Slime,
    Teleport,
    Fence,
}

/// `q1SurfaceKind` in `src/materials/legacy.ts`.
pub fn q1_surface_kind(name: &str) -> Q1SurfaceKind {
    if name.starts_with("sky") {
        Q1SurfaceKind::Sky
    } else if name.starts_with('{') {
        Q1SurfaceKind::Fence
    } else if !name.starts_with('*') {
        Q1SurfaceKind::Ordinary
    } else if name.starts_with("*lava") {
        Q1SurfaceKind::Lava
    } else if name.starts_with("*slime") {
        Q1SurfaceKind::Slime
    } else if name.starts_with("*tele") {
        Q1SurfaceKind::Teleport
    } else {
        Q1SurfaceKind::Water
    }
}
