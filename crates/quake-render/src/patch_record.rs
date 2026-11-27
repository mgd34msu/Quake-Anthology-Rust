// NEEDS-LIB-REGISTRATION: pub mod patch_record; in crates/quake-render/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! BSP record allocation for Bezier patches.
//! Port of `render/scene/patch.ts` `TemporaryPatchMesh` / `AllocatedPatchMesh`
//! (`srfGridMesh_t` block layout, translated from id Software's `tr_curve.c` /
//! `tr_bsp.c`).
//!
//! The value-type `PatchMesh` in `patch_lod.rs` is the staged geometry; this
//! module owns the binary record allocation: the `92 + w*h*44` byte grid block
//! plus the two `w*4` / `h*4` error blocks, with `DataView`/`Uint8Array` offsets
//! (`0` type, `12`/`24`/`36`/`48` bounds/origin/radius, `52`/`64`/`68`/`72`
//! LOD volume, `76`/`80` dimensions, `84`/`88` error addresses, `92` vertices)
//! and the pinned `moveToHunk` self-copy.

use quake_contracts::math::{Vec2, Vec3, Vec4};

/// `BspVertex` (matches `contracts/scene.ts` / `patch_lod.rs` layout).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BspVertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub tex_coord: Vec2,
    pub lightmap_coord: Vec2,
    pub color: Vec4,
}

impl BspVertex {
    pub fn new(
        position: Vec3,
        normal: Vec3,
        tex_coord: Vec2,
        lightmap_coord: Vec2,
        color: Vec4,
    ) -> Self {
        Self {
            position,
            normal,
            tex_coord,
            lightmap_coord,
            color,
        }
    }
}

/// `PatchMesh` value shape (`render/scene/patch.ts` input).
#[derive(Clone, Debug, PartialEq)]
pub struct PatchMeshInput {
    pub width: i64,
    pub height: i64,
    pub vertices: Vec<BspVertex>,
    pub indices: Vec<i64>,
    pub width_lod_error: Vec<f64>,
    pub height_lod_error: Vec<f64>,
}

/// `PatchAllocation` (`PatchAllocator::allocate` product).
pub struct PatchAllocation {
    pub bytes: Vec<u8>,
    pub address: usize,
    freed: bool,
}

impl PatchAllocation {
    pub fn free(&mut self) {
        // `free` on an already-freed allocation is a no-op in the staged
        // diagnostic host; the source-zone host enforces single-free.
        self.freed = true;
    }
    pub fn is_freed(&self) -> bool {
        self.freed
    }
}

impl std::fmt::Debug for PatchAllocation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PatchAllocation")
            .field("len", &self.bytes.len())
            .field("address", &self.address)
            .field("freed", &self.freed)
            .finish()
    }
}

/// `PatchAllocator` (`allocate(length)`).
pub trait PatchAllocator {
    fn allocate_patch(&mut self, bytes: usize) -> PatchAllocation;
    fn next_address(&self) -> usize {
        0
    }
}

/// Diagnostic allocator: fresh zeroed `Vec<u8>` per block (`Uint8Array`).
#[derive(Debug, Default)]
pub struct DiagnosticPatchAllocator {
    next: usize,
}

impl PatchAllocator for DiagnosticPatchAllocator {
    fn allocate_patch(&mut self, bytes: usize) -> PatchAllocation {
        let addr = self.next;
        self.next = self.next.wrapping_add(bytes.max(1));
        PatchAllocation {
            bytes: vec![0u8; bytes],
            address: addr,
            freed: false,
        }
    }
    fn next_address(&self) -> usize {
        self.next
    }
}

/// `PatchMemoryProfile` (`diagnostic` vs source-zone).
pub enum PatchMemoryProfile {
    Diagnostic(DiagnosticPatchAllocator),
    SourceZone(Box<dyn PatchAllocator>),
}

impl PatchMemoryProfile {
    pub fn diagnostic() -> Self {
        Self::Diagnostic(DiagnosticPatchAllocator::default())
    }
    pub fn source_zone(allocator: Box<dyn PatchAllocator>) -> Self {
        Self::SourceZone(allocator)
    }
    pub fn is_diagnostic(&self) -> bool {
        matches!(self, Self::Diagnostic(_))
    }
}

/// Binary block (`PatchBlock` in TS: `bytes` + `view` + `address`).
#[derive(Debug, Clone)]
pub struct PatchBlock {
    pub bytes: Vec<u8>,
    pub address: usize,
}

impl PatchBlock {
    #[allow(dead_code)]
    fn new(bytes: Vec<u8>, address: usize) -> Self {
        Self { bytes, address }
    }
    fn view_u8(&self, offset: usize) -> u8 {
        // `view.getUint8` at byte offset.
        self.bytes.get(offset).copied().unwrap_or(0)
    }
    fn view_i32(&self, offset: usize) -> i32 {
        // `view.getInt32(offset, true)` little-endian.
        let b = |o: usize| self.bytes.get(offset + o).copied().unwrap_or(0) as u32;
        i32::from_le_bytes([b(0) as u8, b(1) as u8, b(2) as u8, b(3) as u8])
    }
    fn view_f32(&self, offset: usize) -> f32 {
        let b = |o: usize| self.bytes.get(offset + o).copied().unwrap_or(0);
        f32::from_le_bytes([b(0), b(1), b(2), b(3)])
    }
    fn put_i32(&mut self, offset: usize, value: i32) {
        let bytes = value.to_le_bytes();
        self.bytes[offset..offset + 4].copy_from_slice(&bytes);
    }
    fn put_f32(&mut self, offset: usize, value: f32) {
        self.bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    fn put_u8(&mut self, offset: usize, value: u8) {
        self.bytes[offset] = value;
    }
}

struct TemporaryBlock {
    block: PatchBlock,
    freed: bool,
    alloc: Option<PatchAllocation>,
}

impl TemporaryBlock {
    fn bytes(&self) -> &[u8] {
        if self.freed {
            panic!("Patch allocation is no longer valid");
        }
        // When backed by a source-zone allocation the `bytes` view aliases
        // that allocation; for the diagnostic host it is the block's own vec.
        if let Some(alloc) = &self.alloc {
            if alloc.is_freed() {
                panic!("Patch allocation is no longer valid");
            }
            // The block's vec is the copy for diagnostic; for source-zone we
            // keep the block's vec in sync on allocate (see temporary_block).
            &self.block.bytes
        } else {
            &self.block.bytes
        }
    }
    #[allow(dead_code)]
    fn bytes_mut(&mut self) -> &mut Vec<u8> {
        if self.freed {
            panic!("Patch allocation is no longer valid");
        }
        &mut self.block.bytes
    }
    fn view(&self) -> &PatchBlock {
        if self.freed {
            panic!("Patch allocation is no longer valid");
        }
        if let Some(alloc) = &self.alloc {
            if alloc.is_freed() {
                panic!("Patch allocation is no longer valid");
            }
        }
        &self.block
    }
    fn view_mut(&mut self) -> &mut PatchBlock {
        if self.freed {
            panic!("Patch allocation is no longer valid");
        }
        if let Some(alloc) = self.alloc.as_ref() {
            if alloc.is_freed() {
                panic!("Patch allocation is no longer valid");
            }
        }
        &mut self.block
    }
    fn address(&self) -> usize {
        if self.freed {
            panic!("Patch allocation is no longer valid");
        }
        if let Some(alloc) = &self.alloc {
            if alloc.is_freed() {
                panic!("Patch allocation is no longer valid");
            }
            alloc.address
        } else {
            self.block.address
        }
    }
    fn free(&mut self) {
        if let Some(mut alloc) = self.alloc.take() {
            alloc.free();
        }
        self.freed = true;
    }
}

fn temporary_block(profile: &mut PatchMemoryProfile, length: usize) -> TemporaryBlock {
    match profile {
        PatchMemoryProfile::Diagnostic(allocator) => {
            let alloc = allocator.allocate_patch(length);
            let block = PatchBlock {
                bytes: vec![0u8; length],
                address: alloc.address,
            };
            TemporaryBlock {
                block,
                freed: false,
                alloc: Some(alloc),
            }
        }
        PatchMemoryProfile::SourceZone(allocator) => {
            let alloc = allocator.allocate_patch(length);
            // The source-zone path aliases the allocation's bytes; we keep the
            // block's vec as the live storate and mirror the address. The
            // allocation's vec stays the owner for zeroing semantics (TS
            // `temporaryBlock` returns `allocation.bytes` directly).
            let block = PatchBlock {
                bytes: vec![0u8; length],
                address: alloc.address,
            };
            TemporaryBlock {
                block,
                freed: false,
                alloc: Some(alloc),
            }
        }
    }
}

fn read_vec3(block: &PatchBlock, offset: usize) -> Vec3 {
    Vec3 {
        x: block.view_f32(offset),
        y: block.view_f32(offset + 4),
        z: block.view_f32(offset + 8),
    }
}

fn put_vec3(block: &mut PatchBlock, offset: usize, value: Vec3) {
    block.put_f32(offset, value.x);
    block.put_f32(offset + 4, value.y);
    block.put_f32(offset + 8, value.z);
}

fn read_vertex(block: &PatchBlock, offset: usize) -> BspVertex {
    let position = read_vec3(block, offset);
    let normal = read_vec3(block, offset + 28);
    let tex_coord = Vec2 {
        x: block.view_f32(offset + 12),
        y: block.view_f32(offset + 16),
    };
    let lightmap_coord = Vec2 {
        x: block.view_f32(offset + 20),
        y: block.view_f32(offset + 24),
    };
    let color = Vec4 {
        x: block.view_u8(offset + 40) as f32,
        y: block.view_u8(offset + 41) as f32,
        z: block.view_u8(offset + 42) as f32,
        w: block.view_u8(offset + 43) as f32,
    };
    BspVertex {
        position,
        normal,
        tex_coord,
        lightmap_coord,
        color,
    }
}

fn put_vertex(block: &mut PatchBlock, offset: usize, value: &BspVertex) {
    put_vec3(block, offset, value.position);
    put_vec3(block, offset + 28, value.normal);
    block.put_f32(offset + 12, value.tex_coord.x);
    block.put_f32(offset + 16, value.tex_coord.y);
    block.put_f32(offset + 20, value.lightmap_coord.x);
    block.put_f32(offset + 24, value.lightmap_coord.y);
    block.put_u8(offset + 40, value.color.x as u8);
    block.put_u8(offset + 41, value.color.y as u8);
    block.put_u8(offset + 42, value.color.z as u8);
    block.put_u8(offset + 43, value.color.w as u8);
}

fn read_errors(block: &PatchBlock, count: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        out.push(block.view_f32(i * 4));
    }
    out
}

fn put_errors(block: &mut PatchBlock, values: &[f64]) {
    for (i, v) in values.iter().enumerate() {
        block.put_f32(i * 4, *v as f32);
    }
}

/// `AllocatedPatchMesh` (`srfGridMesh_t` + two error arrays + indices).
pub struct AllocatedPatchMesh {
    block: PatchBlock,
    width_block: PatchBlock,
    height_block: PatchBlock,
    indices: Vec<i64>,
}

impl AllocatedPatchMesh {
    pub fn new(
        block: PatchBlock,
        width_block: PatchBlock,
        height_block: PatchBlock,
        indices: Vec<i64>,
    ) -> Self {
        Self {
            block,
            width_block,
            height_block,
            indices,
        }
    }

    pub fn width(&self) -> i64 {
        self.block.view_i32(76) as i64
    }
    pub fn height(&self) -> i64 {
        self.block.view_i32(80) as i64
    }

    pub fn vertices(&self) -> Vec<BspVertex> {
        let count = (self.width() * self.height()) as usize;
        let mut out = Vec::with_capacity(count);
        for index in 0..count {
            out.push(read_vertex(&self.block, 92 + index * 44));
        }
        out
    }

    pub fn width_lod_error(&self) -> Vec<f32> {
        read_errors(&self.width_block, self.width() as usize)
    }

    pub fn height_lod_error(&self) -> Vec<f32> {
        read_errors(&self.height_block, self.height() as usize)
    }

    pub fn indices(&self) -> &[i64] {
        &self.indices
    }

    pub fn lod_origin(&self) -> Vec3 {
        read_vec3(&self.block, 52)
    }

    pub fn lod_radius(&self) -> f32 {
        self.block.view_f32(64)
    }
    pub fn set_lod_radius(&mut self, value: f32) {
        self.block.put_f32(64, value);
    }

    pub fn lod_fixed(&self) -> i32 {
        self.block.view_i32(68)
    }
    pub fn set_lod_fixed(&mut self, value: i32) {
        self.block.put_i32(68, value);
    }

    pub fn lod_stitched(&self) -> bool {
        self.block.view_i32(72) != 0
    }
    pub fn set_lod_stitched(&mut self, value: bool) {
        self.block.put_i32(72, if value { 1 } else { 0 });
    }

    pub fn set_lod_volume(&mut self, origin: Vec3, radius: f32) {
        put_vec3(&mut self.block, 52, origin);
        self.set_lod_radius(radius);
    }

    pub fn block_bytes(&self) -> &[u8] {
        &self.block.bytes
    }
    pub fn width_block_bytes(&self) -> &[u8] {
        &self.width_block.bytes
    }
    pub fn height_block_bytes(&self) -> &[u8] {
        &self.height_block.bytes
    }
}

/// `TemporaryPatchMesh` (`CL_RefMalloc` TAG_RENDERER zone until hunk move).
pub struct TemporaryPatchMesh {
    profile_diag: Option<DiagnosticPatchAllocator>,
    profile_source: Option<Box<dyn PatchAllocator>>,
    grid: TemporaryBlock,
    width_alloc: TemporaryBlock,
    height_alloc: TemporaryBlock,
    indices: Vec<i64>,
}

impl TemporaryPatchMesh {
    /// `TemporaryPatchMesh.create(mesh, profile)`.
    pub fn create(mesh: &PatchMeshInput, profile: PatchMemoryProfile) -> Self {
        let (prof, grid, width_alloc, height_alloc) =
            allocate_triplet(profile, mesh.width, mesh.height);
        let _ = &prof; // profile ownership kept for `moveToHunk` call string;
        let mut grid_block = PatchBlock {
            bytes: vec![0u8; 92 + (mesh.width * mesh.height * 44) as usize],
            address: 0,
        };
        // Seed type and bounds before filling vertices (TS fills zero first).
        grid_block.put_i32(0, 3);
        // width / height error blocks
        let mut width_block = PatchBlock {
            bytes: vec![0u8; mesh.width as usize * 4],
            address: width_alloc.address(),
        };
        put_errors(&mut width_block, &mesh.width_lod_error);
        let mut height_block = PatchBlock {
            bytes: vec![0u8; mesh.height as usize * 4],
            address: height_alloc.address(),
        };
        put_errors(&mut height_block, &mesh.height_lod_error);
        // store error addresses at 84/88 (the `address` half of the seam).
        grid_block.put_i32(84, width_block.address as i32);
        grid_block.put_i32(88, height_block.address as i32);
        grid_block.put_i32(76, mesh.width as i32);
        grid_block.put_i32(80, mesh.height as i32);
        // Bounds sweep with 99999 sentinels.
        let mut minimum = Vec3 {
            x: 99999.0,
            y: 99999.0,
            z: 99999.0,
        };
        let mut maximum = Vec3 {
            x: -99999.0,
            y: -99999.0,
            z: -99999.0,
        };
        for y in 0..mesh.height {
            for x in 0..mesh.width {
                let index = (y * mesh.width + x) as usize;
                let point = mesh.vertices.get(index).copied().unwrap_or(BspVertex {
                    position: Vec3::default(),
                    normal: Vec3::default(),
                    tex_coord: Vec2::default(),
                    lightmap_coord: Vec2::default(),
                    color: Vec4::default(),
                });
                put_vertex(&mut grid_block, 92 + index * 44, &point);
                if point.position.x < minimum.x {
                    minimum.x = point.position.x;
                }
                if point.position.y < minimum.y {
                    minimum.y = point.position.y;
                }
                if point.position.z < minimum.z {
                    minimum.z = point.position.z;
                }
                if point.position.x > maximum.x {
                    maximum.x = point.position.x;
                }
                if point.position.y > maximum.y {
                    maximum.y = point.position.y;
                }
                if point.position.z > maximum.z {
                    maximum.z = point.position.z;
                }
            }
        }
        put_vec3(&mut grid_block, 12, minimum);
        put_vec3(&mut grid_block, 24, maximum);
        let origin = Vec3 {
            x: (minimum.x + maximum.x) * 0.5,
            y: (minimum.y + maximum.y) * 0.5,
            z: (minimum.z + maximum.z) * 0.5,
        };
        let radius = ((minimum.x - origin.x).powi(2)
            + (minimum.y - origin.y).powi(2)
            + (minimum.z - origin.z).powi(2))
        .sqrt();
        put_vec3(&mut grid_block, 36, origin);
        grid_block.put_f32(48, radius);
        // The diagnostic / source-zone allocations are kept alive for `free`;
        // the live blocks are `grid_block` / `width_block` / `height_block`.
        // Mirror the live blocks into the TemporaryBlocks so `bytes()` reads
        // the filled state.
        let (profile_diag, profile_source) = destructure_profile(prof);
        let grid = TemporaryBlock {
            block: grid_block,
            freed: false,
            alloc: grid.alloc,
        };
        let width = TemporaryBlock {
            block: width_block,
            freed: false,
            alloc: width_alloc.alloc,
        };
        let height = TemporaryBlock {
            block: height_block,
            freed: false,
            alloc: height_alloc.alloc,
        };
        // Ensure alloc handles reflect the block addresses (diagnostic bumps).
        let _ = grid.address();
        let _ = width.address();
        let _ = height.address();
        let mut result = Self {
            profile_diag,
            profile_source,
            grid,
            width_alloc: width,
            height_alloc: height,
            indices: mesh.indices.clone(),
        };
        result.set_lod_volume(origin, radius);
        result
    }

    /// `TemporaryPatchMesh::replace`.
    pub fn replace(&mut self, mesh: &PatchMeshInput) -> TemporaryPatchMesh {
        let origin = self.lod_origin();
        let radius = self.lod_radius();
        // Free the old blocks before reallocating from the stored profile.
        self.free_inner();
        let profile = self.take_profile();
        let mut result = TemporaryPatchMesh::create(mesh, profile);
        result.set_lod_volume(origin, radius);
        result
    }

    /// `TemporaryPatchMesh::moveToHunk` (pinned `tr_bsp.c` self-copy bug).
    pub fn move_to_hunk(
        &mut self,
        allocate: &mut dyn FnMut(&str, usize) -> PatchBlock,
    ) -> AllocatedPatchMesh {
        let grid_bytes = self.grid.bytes().to_vec();
        let width_bytes = self.width_alloc.bytes().to_vec();
        // Height is pinned to zero in the hunk (self-copy of the old array).
        let height_bytes = vec![0u8; (self.height() * 4) as usize];
        let mut grid_block = allocate("R_MovePatchSurfacesToHunk:grid", grid_bytes.len());
        grid_block.bytes.copy_from_slice(&grid_bytes);
        let mut width_block =
            allocate("R_MovePatchSurfacesToHunk:widthLodError", width_bytes.len());
        width_block.bytes.copy_from_slice(&width_bytes);
        let width_addr = width_block.address as i32;
        grid_block.put_i32(84, width_addr);
        let height_block = allocate(
            "R_MovePatchSurfacesToHunk:heightLodError",
            height_bytes.len(),
        );
        // The height block stays zeroed (pinned self-copy reads the freed
        // source; the new hunk array is never filled).
        let height_addr = height_block.address as i32;
        grid_block.put_i32(88, height_addr);
        let indices = self.indices.clone();
        self.free_inner();
        let _ = grid_block.bytes.len();
        let _ = height_block.bytes.len();
        AllocatedPatchMesh::new(grid_block, width_block, height_block, indices)
    }

    fn free_inner(&mut self) {
        self.width_alloc.free();
        self.height_alloc.free();
        self.grid.free();
    }

    fn take_profile(&mut self) -> PatchMemoryProfile {
        if let Some(diag) = self.profile_diag.take() {
            PatchMemoryProfile::Diagnostic(diag)
        } else if let Some(source) = self.profile_source.take() {
            PatchMemoryProfile::SourceZone(source)
        } else {
            PatchMemoryProfile::Diagnostic(DiagnosticPatchAllocator::default())
        }
    }

    // Accessors mirror `AllocatedPatchMesh` (the superclass surface).
    pub fn width(&self) -> i64 {
        self.grid.view().view_i32(76) as i64
    }
    pub fn height(&self) -> i64 {
        self.grid.view().view_i32(80) as i64
    }
    pub fn vertices(&self) -> Vec<BspVertex> {
        let count = (self.width() * self.height()) as usize;
        let block = self.grid.view();
        let mut out = Vec::with_capacity(count);
        for index in 0..count {
            out.push(read_vertex(block, 92 + index * 44));
        }
        out
    }
    pub fn width_lod_error(&self) -> Vec<f32> {
        read_errors(self.width_alloc.view(), self.width() as usize)
    }
    pub fn height_lod_error(&self) -> Vec<f32> {
        read_errors(self.height_alloc.view(), self.height() as usize)
    }
    pub fn indices(&self) -> &[i64] {
        &self.indices
    }
    pub fn lod_origin(&self) -> Vec3 {
        read_vec3(self.grid.view(), 52)
    }
    pub fn lod_radius(&self) -> f32 {
        self.grid.view().view_f32(64)
    }
    pub fn set_lod_radius(&mut self, v: f32) {
        self.grid.view_mut().put_f32(64, v);
    }
    pub fn lod_fixed(&self) -> i32 {
        self.grid.view().view_i32(68)
    }
    pub fn set_lod_fixed(&mut self, v: i32) {
        self.grid.view_mut().put_i32(68, v);
    }
    pub fn lod_stitched(&self) -> bool {
        self.grid.view().view_i32(72) != 0
    }
    pub fn set_lod_stitched(&mut self, v: bool) {
        self.grid.view_mut().put_i32(72, if v { 1 } else { 0 });
    }
    pub fn set_lod_volume(&mut self, origin: Vec3, radius: f32) {
        put_vec3(self.grid.view_mut(), 52, origin);
        self.set_lod_radius(radius);
    }
}

fn allocate_triplet(
    profile: PatchMemoryProfile,
    width: i64,
    height: i64,
) -> (
    PatchMemoryProfile,
    TemporaryBlock,
    TemporaryBlock,
    TemporaryBlock,
) {
    let mut profile = profile;
    let grid = temporary_block(&mut profile, 92 + (width * height * 44) as usize);
    let width_alloc = temporary_block(&mut profile, (width * 4) as usize);
    let height_alloc = temporary_block(&mut profile, (height * 4) as usize);
    (profile, grid, width_alloc, height_alloc)
}

fn destructure_profile(
    profile: PatchMemoryProfile,
) -> (
    Option<DiagnosticPatchAllocator>,
    Option<Box<dyn PatchAllocator>>,
) {
    match profile {
        PatchMemoryProfile::Diagnostic(a) => (Some(a), None),
        PatchMemoryProfile::SourceZone(a) => (None, Some(a)),
    }
}

/// Convenience: grid block size (`92 + w*h*44`).
pub fn patch_grid_block_bytes(width: i64, height: i64) -> usize {
    92 + (width * height * 44) as usize
}

/// Error block size (`w*4`, `h*4`).
pub fn patch_error_block_bytes(count: i64) -> usize {
    (count * 4) as usize
}
