// SPDX-License-Identifier: GPL-2.0-or-later
//! Renderer devices.
//! Port of `src/render/` (device surface subset).

#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::large_enum_variant,
    clippy::result_large_err,
    clippy::should_implement_trait,
    clippy::new_without_default,
    clippy::len_without_is_empty,
    clippy::wrong_self_convention,
    clippy::doc_lazy_continuation
)]

pub mod alias_lighting;
pub mod attachment;
pub mod camera_spline;
pub mod cg_borders;
pub mod cinematic_presentation;
pub mod console_metrics;
pub mod cpu_commands;
pub mod cpu_fog;
pub mod cpu_images;
pub mod cpu_lighting;
pub mod cpu_lines;
pub mod cpu_opaque;
pub mod cpu_rasterizer;
pub mod cpu_source;
pub mod damage_blend;
pub mod debug_graph;
pub mod debug_shapes;
pub mod debug_shapes_scene;
pub mod device;
pub mod execution;
pub mod flare;
pub mod fog;
pub mod geometry;
pub mod gl;
pub mod gl_buffers;
pub mod gl_depth_atlas;
pub mod gl_fog;
pub mod gl_fog_shader;
pub mod gl_native;
pub mod gl_object_opacity;
pub mod gl_output_gamma;
pub mod gl_programs;
pub mod gl_renderer;
pub mod gl_shadow_shader;
pub mod gl_textures;
pub mod image_journal;
pub mod image_policy;
pub mod kfont;
pub mod lighting;
pub mod material_registrations;
pub mod materials;
pub mod md3_bounds;
pub mod models_attachment;
pub mod models_grip;
pub mod models_light_sampler;
pub mod models_lighting;
pub mod models_pose;
pub mod models_prepare;
pub mod models_renderer;
pub mod models_replacements;
pub mod models_types;
pub mod output_gamma;
pub mod particles_legacy;
pub mod particles_primitives;
pub mod patch_lod;
pub mod portal;
pub mod q1_fog;
pub mod q2_image;
pub mod q2_lighting;
pub mod q2_sky;
pub mod q3_hardware;
pub mod q3_metrics;
pub mod raster;
pub mod refdef;
pub mod replacement_policy;
pub mod resources;
pub mod row_parallel;
pub mod scene_frame;
pub mod scene_submissions;
pub mod shadedots;
pub mod shader_registry;
pub mod shaders;
pub mod shadow_bounds;
pub mod shadow_flags;
pub mod shadow_geometry;
pub mod shadows;
pub mod skin;
pub mod source;
pub mod source_sort;
pub mod source_state;
pub mod sprites;
pub mod stencil_shadow;
pub mod submissions;
pub mod text_atlas;
pub mod text_draw2d;
pub mod textures;
pub mod transform;
pub mod triangle;
pub mod triangle_kernel;
pub mod view;
pub mod visibility;
pub mod vmath;
pub mod worker;
pub mod worker_protocol;
pub mod worker_runtime;
pub mod worker_transport;
pub mod world;
pub mod world_text;

pub use device::{NullDevice, RenderDevice, RenderStats};
pub use geometry::{clip_decal_polygon, clip_decal_polygon_planes, DecalVertex};
pub use models_types::{ModelGroupContext, ModelSkinningFrame, ModelVertexLighting};
pub use output_gamma::apply_underwater_warp_rgba;
pub use scene_world::{Q3SceneWorld, SourceSceneMaterials};
pub use skin::flood_skin;

pub use raster::{
    draw_triangle, gl_capability, gl_draw_arrays, post_triangle_vertices, Framebuffer, GlCapability,
};
pub mod camera_application;
pub mod cpu_execution;
pub mod gl_backend;
pub mod material2d;
pub mod particles_q3_system;
pub mod patch_record;
pub mod q1_fog_state;
pub mod row_worker_pump;
pub mod scene_world;
pub mod worker_entry;
