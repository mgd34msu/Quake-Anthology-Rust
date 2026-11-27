// SPDX-License-Identifier: GPL-2.0-or-later
//! Faithful Rust port of the TypeScript Quake Anthology UI system:
//! - `theme`: Exact TS type scales, colors, accessibility transforms, 640x480 layout fit.
//! - `controller`: `UiController` stack, focus, scrolling, sliders, choices, text entry, lists, binding capture.
//! - `turntable`: Live software-rasterized 3D character turntable preview (Q1 MDL, Q2 MD2, Q3 MD3).
//! - `settings`: Complete persistent settings & keybinding table.
//! - `menus`: Every TS startup, Custom Game builder, server browser, library, mods, saves, options, and in-game menu.

pub mod controller;
pub mod menus;
pub mod settings;
pub mod theme;
pub mod turntable;
