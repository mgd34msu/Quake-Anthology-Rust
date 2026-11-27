// SPDX-License-Identifier: GPL-2.0-or-later
//! Integration tests for Q2 Classic (API v3) and Rerelease (API v2023) C ABI
//! layouts, emulated trace/cvar writes, sparse high-base PE64 mapping/rebasing,
//! guest module magic detection, and the 162-entry `bytedirs` table.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::mem::{offset_of, size_of};

use quake_guest::classic_layout::{classic_q2_exports, classic_q2_imports};
use quake_guest::map::{map_pe_image_full, map_pe_into_sparse_memory};
use quake_guest::native_so::{
    classic_game_import_table, detect_guest_module_format, next_modified_count,
    rerelease_game_import_table, reset_native_q2_trampoline_state, ClassicCplaneC,
    ClassicCsurfaceC, ClassicCvarC, ClassicTraceC, ClassicUsercmdC, GuestModuleFormat,
    RereleaseCsurfaceC, RereleaseCvarC, RereleaseGameExportC, RereleaseGameImportC,
    RereleaseTraceC, RereleaseUsercmdC, Q2_CLASSIC_API_VERSION, Q2_RERELEASE_API_VERSION,
    QUAKEC_PROG_VERSION, QVM_MAGIC, QVM_MAGIC_VER2,
};
use quake_guest::pe::parse_pe_full;
use quake_guest::q2_emulated_dll::{
    encode_classic_trace_32, encode_rerelease_trace_64, EmulatedQ2DllHost, EmulatedQ2Edition,
    CLASSIC_Q2_TRACE_BYTES, RERELEASE_Q2_TRACE_BYTES,
};
use quake_guest::q2_rerelease_api::{game_exports, game_imports};
use quake_guest::q2_rerelease_imports::{
    best_dir_byte, byte_to_dir, SizeBuf, Vec3, NUMVERTEXNORMALS, Q2_BYTEDIRS,
};
use quake_guest::q2_rerelease_layout::{export_table_layout, field_offset, import_table_layout};
use quake_guest::sparse_memory::SparseGuestMemory;

// ---------------------------------------------------------------------------
// 1. Struct sizes, field offsets & function pointer ABI checks
// ---------------------------------------------------------------------------

#[test]
fn rerelease_and_classic_c_abi_layouts_match_qsrc_headers() {
    // Classic API v3 (`quake-2/game/q_shared.h`)
    assert_eq!(size_of::<ClassicCplaneC>(), 20);
    assert_eq!(size_of::<ClassicCsurfaceC>(), 24);
    assert_eq!(size_of::<ClassicUsercmdC>(), 16);
    assert_eq!(offset_of!(ClassicTraceC, allsolid), 0);
    assert_eq!(offset_of!(ClassicTraceC, startsolid), 4);
    assert_eq!(offset_of!(ClassicTraceC, fraction), 8);
    assert_eq!(offset_of!(ClassicTraceC, endpos), 12);
    assert_eq!(offset_of!(ClassicTraceC, plane), 24);

    // Rerelease API v2023 (`quake2-rerelease-dll/rerelease/game.h`)
    assert_eq!(size_of::<RereleaseCsurfaceC>(), 60);
    assert_eq!(size_of::<RereleaseUsercmdC>(), 28);
    assert_eq!(offset_of!(RereleaseUsercmdC, msec), 0);
    assert_eq!(offset_of!(RereleaseUsercmdC, buttons), 1);
    assert_eq!(offset_of!(RereleaseUsercmdC, angles), 4);
    assert_eq!(offset_of!(RereleaseUsercmdC, forwardmove), 16);
    assert_eq!(offset_of!(RereleaseUsercmdC, sidemove), 20);
    assert_eq!(offset_of!(RereleaseUsercmdC, server_frame), 24);

    assert_eq!(offset_of!(RereleaseTraceC, allsolid), 0);
    assert_eq!(offset_of!(RereleaseTraceC, startsolid), 1);
    assert_eq!(offset_of!(RereleaseTraceC, fraction), 4);
    assert_eq!(offset_of!(RereleaseTraceC, endpos), 8);
    assert_eq!(offset_of!(RereleaseTraceC, plane), 20);

    #[cfg(target_pointer_width = "64")]
    {
        assert_eq!(size_of::<ClassicTraceC>(), 72);
        assert_eq!(offset_of!(ClassicTraceC, surface), 48);
        assert_eq!(offset_of!(ClassicTraceC, contents), 56);
        assert_eq!(offset_of!(ClassicTraceC, ent), 64);
        assert_eq!(size_of::<ClassicCvarC>(), 48);
        assert_eq!(offset_of!(ClassicCvarC, modified), 28);
        assert_eq!(offset_of!(ClassicCvarC, value), 32);
        assert_eq!(offset_of!(ClassicCvarC, next), 40);

        assert_eq!(size_of::<RereleaseTraceC>(), 96);
        assert_eq!(offset_of!(RereleaseTraceC, surface), 40);
        assert_eq!(offset_of!(RereleaseTraceC, contents), 48);
        assert_eq!(offset_of!(RereleaseTraceC, ent), 56);
        assert_eq!(offset_of!(RereleaseTraceC, plane2), 64);
        assert_eq!(offset_of!(RereleaseTraceC, surface2), 88);

        assert_eq!(size_of::<RereleaseCvarC>(), 56);
        assert_eq!(offset_of!(RereleaseCvarC, flags), 24);
        assert_eq!(offset_of!(RereleaseCvarC, modified_count), 28);
        assert_eq!(offset_of!(RereleaseCvarC, value), 32);
        assert_eq!(offset_of!(RereleaseCvarC, next), 40);
        assert_eq!(offset_of!(RereleaseCvarC, integer), 48);
    }

    // Verify exact function pointer signatures (`channel: u8`, `RereleaseTraceC`,
    // `RereleaseCvarC`, `RereleaseUsercmdC`).
    let imp: RereleaseGameImportC = rerelease_game_import_table();
    let _: unsafe extern "C" fn(*mut c_void, u8, c_int, f32, f32, f32) = imp.sound.unwrap();
    let _: unsafe extern "C" fn(*const f32, *mut c_void, u8, c_int, f32, f32, f32) =
        imp.positioned_sound.unwrap();
    let _: unsafe extern "C" fn(
        *mut c_void,
        *const f32,
        *mut c_void,
        u8,
        c_int,
        f32,
        f32,
        f32,
        u32,
    ) = imp.local_sound.unwrap();
    let _: unsafe extern "C" fn(
        *const f32,
        *const f32,
        *const f32,
        *const f32,
        *const c_void,
        c_int,
    ) -> RereleaseTraceC = imp.trace.unwrap();
    let _: unsafe extern "C" fn(
        *mut c_void,
        *const f32,
        *const f32,
        *const f32,
        *const f32,
        c_int,
    ) -> RereleaseTraceC = imp.clip.unwrap();
    let _: unsafe extern "C" fn(*const c_char, *const c_char, u32) -> *mut RereleaseCvarC =
        imp.cvar.unwrap();

    unsafe extern "C" fn dummy_client_think(_ent: *mut c_void, _cmd: *mut RereleaseUsercmdC) {}
    let exp = RereleaseGameExportC {
        apiversion: Q2_RERELEASE_API_VERSION,
        pre_init: None,
        init: None,
        shutdown: None,
        spawn_entities: None,
        write_game_json: None,
        read_game_json: None,
        write_level_json: None,
        read_level_json: None,
        can_save: None,
        client_choose_slot: None,
        client_connect: None,
        client_begin: None,
        client_userinfo_changed: None,
        client_disconnect: None,
        client_command: None,
        client_think: Some(dummy_client_think),
        run_frame: None,
        prep_frame: None,
        server_command: None,
        edicts: std::ptr::null_mut(),
        edict_size: 0,
        num_edicts: 0,
        max_edicts: 0,
        server_flags: 0,
        pmove: None,
        get_extension: None,
        bot_set_weapon: None,
        bot_trigger_edict: None,
        bot_use_item: None,
        bot_get_item_id: None,
        edict_force_look_at_point: None,
        bot_picked_up_item: None,
        entity_is_visible_to_player: None,
        get_shadow_light_data: None,
    };
    assert!(exp.client_think.is_some());
}

#[test]
fn native_rerelease_trampolines_trace_clip_sound_and_cvar_counters() {
    reset_native_q2_trampoline_state();
    let rr = rerelease_game_import_table();

    let start = [1.0f32, 2.0, 3.0];
    let end = [64.0f32, -32.5, 18.25];
    unsafe {
        let tr = (rr.trace.unwrap())(
            start.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            end.as_ptr(),
            std::ptr::null(),
            1,
        );
        assert!(!tr.allsolid);
        assert!(!tr.startsolid);
        assert_eq!(tr.fraction, 1.0);
        assert_eq!(tr.endpos, end);
        assert!(tr.surface.is_null());
        assert_eq!(tr.contents, 0);
        assert!(tr.ent.is_null());
        assert!(tr.surface2.is_null());

        let cl = (rr.clip.unwrap())(
            std::ptr::null_mut(),
            start.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            end.as_ptr(),
            1,
        );
        assert_eq!(cl.fraction, 1.0);
        assert_eq!(cl.endpos, end);
        assert!(cl.surface2.is_null());

        // `soundchan_t` is `uint8_t`: CHAN_WEAPON (1) | CHAN_RELIABLE (16) = 17.
        let chan: u8 = 1 | 16;
        (rr.sound.unwrap())(std::ptr::null_mut(), chan, 5, 1.0, 1.0, 0.0);
        (rr.positioned_sound.unwrap())(end.as_ptr(), std::ptr::null_mut(), chan, 5, 1.0, 1.0, 0.0);
        (rr.local_sound.unwrap())(
            std::ptr::null_mut(),
            end.as_ptr(),
            std::ptr::null_mut(),
            chan,
            5,
            1.0,
            1.0,
            0.0,
            42,
        );

        let name = CString::new("sv_gravity").unwrap();
        let v1 = CString::new("800").unwrap();
        let v2 = CString::new("400").unwrap();
        let v3 = CString::new("-12.75").unwrap();

        let cv = (rr.cvar.unwrap())(name.as_ptr(), v1.as_ptr(), 4);
        assert!(!cv.is_null());
        assert_eq!((*cv).flags, 4);
        assert_eq!((*cv).modified_count, 1);
        assert_eq!((*cv).value, 800.0);
        assert_eq!((*cv).integer, 800);

        // Second `cvar()` call on an existing cvar merges flags without overwriting value.
        let cv_again = (rr.cvar.unwrap())(name.as_ptr(), v2.as_ptr(), 8);
        assert_eq!(cv_again, cv);
        assert_eq!((*cv).flags, 12);
        assert_eq!((*cv).modified_count, 1);
        assert_eq!((*cv).integer, 800);

        // `cvar_set()` with a changed value increments `modified_count` and updates `integer`.
        let cv_set = (rr.cvar_set.unwrap())(name.as_ptr(), v2.as_ptr());
        assert_eq!(cv_set, cv);
        assert_eq!((*cv).modified_count, 2);
        assert_eq!((*cv).value, 400.0);
        assert_eq!((*cv).integer, 400);
        assert_eq!(CStr::from_ptr((*cv).string).to_str().unwrap(), "400");

        // Unchanged value does not spuriously bump `modified_count`.
        let _ = (rr.cvar_set.unwrap())(name.as_ptr(), v2.as_ptr());
        assert_eq!((*cv).modified_count, 2);

        // `cvar_forceset()` updates value, integer (truncated), and increments `modified_count`.
        let _ = (rr.cvar_forceset.unwrap())(name.as_ptr(), v3.as_ptr());
        assert_eq!((*cv).modified_count, 3);
        assert_eq!((*cv).value, -12.75);
        assert_eq!((*cv).integer, -12);

        // Classic API v3 cvar still functions independently.
        let classic = classic_game_import_table();
        let cl_cv = (classic.cvar.unwrap())(name.as_ptr(), v1.as_ptr(), 0);
        assert!(!cl_cv.is_null());
        assert_eq!((*cl_cv).modified, 1);
        assert_eq!((*cl_cv).value, 800.0);
    }

    assert_eq!(next_modified_count(1), 2);
    assert_eq!(next_modified_count(-1), 1);
}

// ---------------------------------------------------------------------------
// 2. Trace encoders & synthetic PE32 / PE64 EmulatedQ2DllHost execution
// ---------------------------------------------------------------------------

#[test]
fn trace_encoders_fill_all_56_classic_and_96_rerelease_bytes() {
    let classic = encode_classic_trace_32([10.0, -20.5, 30.25], 0x1234_5678);
    assert_eq!(classic.len(), CLASSIC_Q2_TRACE_BYTES);
    assert_eq!(classic.len(), 56);
    assert_eq!(i32::from_le_bytes(classic[0..4].try_into().unwrap()), 0);
    assert_eq!(i32::from_le_bytes(classic[4..8].try_into().unwrap()), 0);
    assert_eq!(f32::from_le_bytes(classic[8..12].try_into().unwrap()), 1.0);
    assert_eq!(
        f32::from_le_bytes(classic[12..16].try_into().unwrap()),
        10.0
    );
    assert_eq!(
        f32::from_le_bytes(classic[16..20].try_into().unwrap()),
        -20.5
    );
    assert_eq!(
        f32::from_le_bytes(classic[20..24].try_into().unwrap()),
        30.25
    );
    assert!(classic[24..52].iter().all(|&b| b == 0));
    assert_eq!(
        u32::from_le_bytes(classic[52..56].try_into().unwrap()),
        0x1234_5678
    );

    let rr = encode_rerelease_trace_64([10.0, -20.5, 30.25], 0x0000_0001_8000_2040);
    assert_eq!(rr.len(), RERELEASE_Q2_TRACE_BYTES);
    assert_eq!(rr.len(), 96);
    assert_eq!(rr[0], 0); // allsolid
    assert_eq!(rr[1], 0); // startsolid
    assert_eq!(f32::from_le_bytes(rr[4..8].try_into().unwrap()), 1.0);
    assert_eq!(f32::from_le_bytes(rr[8..12].try_into().unwrap()), 10.0);
    assert_eq!(f32::from_le_bytes(rr[12..16].try_into().unwrap()), -20.5);
    assert_eq!(f32::from_le_bytes(rr[16..20].try_into().unwrap()), 30.25);
    assert!(rr[20..56].iter().all(|&b| b == 0));
    assert_eq!(
        u64::from_le_bytes(rr[56..64].try_into().unwrap()),
        0x0000_0001_8000_2040
    );
    assert!(rr[64..96].iter().all(|&b| b == 0));
}

/// Build a minimal valid PE32 (`is_64bit = false`) or PE32+ (`is_64bit = true`)
/// DLL exporting `GetGameAPI` at `.text` RVA `0x1000`, with `.data` at RVA
/// `0x2000`, `.rdata` (export directory) at RVA `0x3000`, and optional `.reloc`
/// at RVA `0x4000` (each `dir64_reloc_rvas` entry is an RVA inside `.data`
/// carrying an `IMAGE_REL_BASED_DIR64` fixup).
fn build_synthetic_q2_pe(
    is_64bit: bool,
    image_base: u64,
    text_code: &[u8],
    data_bytes: &[u8],
    dir64_reloc_rvas: &[u32],
) -> Vec<u8> {
    let section_alignment: u32 = 0x1000;
    let file_alignment: u32 = 0x200;
    let header_size: u32 = 0x200;

    let has_reloc = !dir64_reloc_rvas.is_empty();
    let num_sections: u16 = if has_reloc { 4 } else { 3 };
    let image_size: u32 = if has_reloc { 0x5000 } else { 0x4000 };

    // Build `.rdata` export directory (RVA 0x3000): 1 named export `GetGameAPI` -> RVA 0x1000.
    let mut rdata = vec![0u8; 0x200];
    let rdata_rva: u32 = 0x3000;
    let eat_off = 40usize;
    let ent_off = 44usize;
    let ord_off = 48usize;
    let dll_name_off = 64usize;
    let fn_name_off = 80usize;
    // IMAGE_EXPORT_DIRECTORY (40 bytes)
    rdata[12..16].copy_from_slice(&(rdata_rva + dll_name_off as u32).to_le_bytes()); // Name
    rdata[16..20].copy_from_slice(&1u32.to_le_bytes()); // Base
    rdata[20..24].copy_from_slice(&1u32.to_le_bytes()); // NumberOfFunctions
    rdata[24..28].copy_from_slice(&1u32.to_le_bytes()); // NumberOfNames
    rdata[28..32].copy_from_slice(&(rdata_rva + eat_off as u32).to_le_bytes()); // AddressOfFunctions
    rdata[32..36].copy_from_slice(&(rdata_rva + ent_off as u32).to_le_bytes()); // AddressOfNames
    rdata[36..40].copy_from_slice(&(rdata_rva + ord_off as u32).to_le_bytes()); // AddressOfNameOrdinals
    rdata[eat_off..eat_off + 4].copy_from_slice(&0x1000u32.to_le_bytes()); // GetGameAPI RVA
    rdata[ent_off..ent_off + 4].copy_from_slice(&(rdata_rva + fn_name_off as u32).to_le_bytes());
    rdata[ord_off..ord_off + 2].copy_from_slice(&0u16.to_le_bytes());
    rdata[dll_name_off..dll_name_off + 9].copy_from_slice(b"game.dll\0");
    rdata[fn_name_off..fn_name_off + 11].copy_from_slice(b"GetGameAPI\0");
    let export_dir_len: u32 = 96;

    // Build optional `.reloc` (RVA 0x4000), grouping by 4 KiB page.
    let mut reloc_bytes = Vec::new();
    if has_reloc {
        let mut by_page: std::collections::BTreeMap<u32, Vec<u16>> =
            std::collections::BTreeMap::new();
        for &rva in dir64_reloc_rvas {
            let page = rva & !0xfff;
            let entry = (10u16 << 12) | ((rva & 0xfff) as u16); // IMAGE_REL_BASED_DIR64
            by_page.entry(page).or_default().push(entry);
        }
        for (page, mut entries) in by_page {
            if entries.len() % 2 != 0 {
                entries.push(0); // IMAGE_REL_BASED_ABSOLUTE padding
            }
            let block_size = (8 + entries.len() * 2) as u32;
            reloc_bytes.extend_from_slice(&page.to_le_bytes());
            reloc_bytes.extend_from_slice(&block_size.to_le_bytes());
            for e in entries {
                reloc_bytes.extend_from_slice(&e.to_le_bytes());
            }
        }
    }
    let reloc_dir_len = reloc_bytes.len() as u32;

    let text_raw_size =
        text_code.len().max(1).div_ceil(file_alignment as usize) * file_alignment as usize;
    let data_raw_size =
        data_bytes.len().max(1).div_ceil(file_alignment as usize) * file_alignment as usize;
    let rdata_raw_size = rdata.len();
    let reloc_raw_size = if has_reloc {
        reloc_bytes.len().div_ceil(file_alignment as usize) * file_alignment as usize
    } else {
        0
    };

    let text_raw_off = header_size;
    let data_raw_off = text_raw_off + text_raw_size as u32;
    let rdata_raw_off = data_raw_off + data_raw_size as u32;
    let reloc_raw_off = rdata_raw_off + rdata_raw_size as u32;
    let file_len = (reloc_raw_off as usize) + reloc_raw_size;

    let mut pe = vec![0u8; file_len];
    // DOS header
    pe[0..2].copy_from_slice(b"MZ");
    let pe_off: usize = 0x40;
    pe[0x3c..0x40].copy_from_slice(&(pe_off as u32).to_le_bytes());
    pe[pe_off..pe_off + 4].copy_from_slice(b"PE\0\0");

    // COFF header
    let coff = pe_off + 4;
    let machine: u16 = if is_64bit { 0x8664 } else { 0x014c };
    let opt_size: u16 = if is_64bit { 240 } else { 224 };
    pe[coff..coff + 2].copy_from_slice(&machine.to_le_bytes());
    pe[coff + 2..coff + 4].copy_from_slice(&num_sections.to_le_bytes());
    pe[coff + 16..coff + 18].copy_from_slice(&opt_size.to_le_bytes());
    pe[coff + 18..coff + 20].copy_from_slice(&0x2022u16.to_le_bytes()); // EXECUTABLE_IMAGE | DLL

    // Optional header
    let opt = coff + 20;
    let magic: u16 = if is_64bit { 0x020b } else { 0x010b };
    pe[opt..opt + 2].copy_from_slice(&magic.to_le_bytes());
    pe[opt + 16..opt + 20].copy_from_slice(&0u32.to_le_bytes()); // AddressOfEntryPoint = 0 (no DllMain)
    if is_64bit {
        pe[opt + 24..opt + 32].copy_from_slice(&image_base.to_le_bytes());
    } else {
        pe[opt + 28..opt + 32].copy_from_slice(&(image_base as u32).to_le_bytes());
    }
    pe[opt + 32..opt + 36].copy_from_slice(&section_alignment.to_le_bytes());
    pe[opt + 36..opt + 40].copy_from_slice(&file_alignment.to_le_bytes());
    pe[opt + 56..opt + 60].copy_from_slice(&image_size.to_le_bytes());
    pe[opt + 60..opt + 64].copy_from_slice(&header_size.to_le_bytes());

    let dir_off = opt + if is_64bit { 112 } else { 96 };
    pe[dir_off - 4..dir_off].copy_from_slice(&16u32.to_le_bytes()); // NumberOfRvaAndSizes
                                                                    // Directory 0: Export
    pe[dir_off..dir_off + 4].copy_from_slice(&rdata_rva.to_le_bytes());
    pe[dir_off + 4..dir_off + 8].copy_from_slice(&export_dir_len.to_le_bytes());
    // Directory 5: BaseReloc
    if has_reloc {
        let reloc_entry = dir_off + 5 * 8;
        pe[reloc_entry..reloc_entry + 4].copy_from_slice(&0x4000u32.to_le_bytes());
        pe[reloc_entry + 4..reloc_entry + 8].copy_from_slice(&reloc_dir_len.to_le_bytes());
    }

    // Section headers
    let sec_table = opt + opt_size as usize;
    let write_sec = |buf: &mut [u8],
                     idx: usize,
                     name: &[u8; 8],
                     vsize: u32,
                     rva: u32,
                     raw_sz: u32,
                     raw_off: u32,
                     chars: u32| {
        let at = sec_table + idx * 40;
        buf[at..at + 8].copy_from_slice(name);
        buf[at + 8..at + 12].copy_from_slice(&vsize.to_le_bytes());
        buf[at + 12..at + 16].copy_from_slice(&rva.to_le_bytes());
        buf[at + 16..at + 20].copy_from_slice(&raw_sz.to_le_bytes());
        buf[at + 20..at + 24].copy_from_slice(&raw_off.to_le_bytes());
        buf[at + 36..at + 40].copy_from_slice(&chars.to_le_bytes());
    };
    write_sec(
        &mut pe,
        0,
        b".text\0\0\0",
        0x1000,
        0x1000,
        text_raw_size as u32,
        text_raw_off,
        0x6000_0020, // RX
    );
    write_sec(
        &mut pe,
        1,
        b".data\0\0\0",
        0x1000,
        0x2000,
        data_raw_size as u32,
        data_raw_off,
        0xc000_0040, // RW
    );
    write_sec(
        &mut pe,
        2,
        b".rdata\0\0",
        0x1000,
        0x3000,
        rdata_raw_size as u32,
        rdata_raw_off,
        0x4000_0040, // R
    );
    if has_reloc {
        write_sec(
            &mut pe,
            3,
            b".reloc\0\0",
            0x1000,
            0x4000,
            reloc_raw_size as u32,
            reloc_raw_off,
            0x4200_0040, // R
        );
    }

    pe[text_raw_off as usize..text_raw_off as usize + text_code.len()].copy_from_slice(text_code);
    pe[data_raw_off as usize..data_raw_off as usize + data_bytes.len()].copy_from_slice(data_bytes);
    pe[rdata_raw_off as usize..rdata_raw_off as usize + rdata.len()].copy_from_slice(&rdata);
    if has_reloc {
        pe[reloc_raw_off as usize..reloc_raw_off as usize + reloc_bytes.len()]
            .copy_from_slice(&reloc_bytes);
    }
    pe
}

#[test]
fn emulated_classic_pe32_writes_full_56_byte_trace_and_cvar() {
    let base: u32 = 0x1000_0000;
    let data_va = base + 0x2000;
    // `.data` layout:
    //   0x000..0x060: game_export_t (80 bytes)
    //   0x080..0x084: saved `gi` pointer
    //   0x090..0x09c: endpos vec3 [12.5, -34.25, 56.0]
    //   0x0a0..0x0ac: start vec3 [0.0, 0.0, 0.0]
    //   0x100..0x138: 56-byte trace_t buffer (pre-poisoned with 0xAA!)
    //   0x140..0x144: saved cvar_t* pointer
    //   0x160..0x170: "sv_gravity\0"
    //   0x170..0x180: "800\0"
    //   0x180..0x190: "450\0"
    let export_va = data_va;
    let gi_slot_va = data_va + 0x80;
    let end_va = data_va + 0x90;
    let start_va = data_va + 0xa0;
    let trace_buf_va = data_va + 0x100;
    let cvar_slot_va = data_va + 0x140;
    let name_va = data_va + 0x160;
    let val1_va = data_va + 0x170;
    let val2_va = data_va + 0x180;

    let init_rva: u32 = 0x1040;
    let init_va = base + init_rva;

    let trace_off = classic_q2_imports()
        .iter()
        .position(|i| i.name == "trace")
        .unwrap() as u32
        * 4;
    let cvar_off = classic_q2_imports()
        .iter()
        .position(|i| i.name == "cvar")
        .unwrap() as u32
        * 4;
    let cvar_set_off = classic_q2_imports()
        .iter()
        .position(|i| i.name == "cvar_set")
        .unwrap() as u32
        * 4;
    let init_export_off = classic_q2_exports()
        .iter()
        .find(|(n, _)| *n == "Init")
        .unwrap()
        .1
        .offset;

    let mut data = vec![0u8; 0x200];
    data[0..4].copy_from_slice(&Q2_CLASSIC_API_VERSION.to_le_bytes());
    data[init_export_off..init_export_off + 4].copy_from_slice(&init_va.to_le_bytes());
    data[0x90..0x94].copy_from_slice(&12.5f32.to_le_bytes());
    data[0x94..0x98].copy_from_slice(&(-34.25f32).to_le_bytes());
    data[0x98..0x9c].copy_from_slice(&56.0f32.to_le_bytes());
    // Poison every byte of the 56-byte trace_t buffer + 4-byte guard after it.
    data[0x100..0x138].fill(0xAA);
    data[0x138..0x13c].fill(0x55);
    data[0x160..0x16b].copy_from_slice(b"sv_gravity\0");
    data[0x170..0x174].copy_from_slice(b"800\0");
    data[0x180..0x184].copy_from_slice(b"450\0");

    // `.text`:
    //   0x1000 GetGameAPI(gi): save [esp+4] -> [gi_slot_va], return export_va
    let mut text = vec![0x90u8; 0x200];
    let mut g = Vec::new();
    g.extend_from_slice(&[0x8b, 0x44, 0x24, 0x04]); // mov eax, [esp+4]
    g.push(0xa3);
    g.extend_from_slice(&gi_slot_va.to_le_bytes()); // mov [gi_slot_va], eax
    g.push(0xb8);
    g.extend_from_slice(&export_va.to_le_bytes()); // mov eax, export_va
    g.push(0xc3); // ret
    text[0..g.len()].copy_from_slice(&g);

    //   0x1040 Init():
    //     1) gi->trace(sret=trace_buf_va, start, NULL, NULL, end, NULL, 1) (cdecl)
    //     2) gi->cvar("sv_gravity", "800", 0) -> [cvar_slot_va]
    //     3) gi->cvar_set("sv_gravity", "450")
    let mut c = Vec::new();
    // mov ebx, [gi_slot_va]
    c.extend_from_slice(&[0x8b, 0x1d]);
    c.extend_from_slice(&gi_slot_va.to_le_bytes());
    // Push args right-to-left: mask(1), passent(0), end, maxs(0), mins(0), start, sret
    let push_imm32 = |out: &mut Vec<u8>, v: u32| {
        out.push(0x68);
        out.extend_from_slice(&v.to_le_bytes());
    };
    push_imm32(&mut c, 1);
    push_imm32(&mut c, 0);
    push_imm32(&mut c, end_va);
    push_imm32(&mut c, 0);
    push_imm32(&mut c, 0);
    push_imm32(&mut c, start_va);
    push_imm32(&mut c, trace_buf_va);
    // call [ebx + trace_off]
    c.extend_from_slice(&[0xff, 0x93]);
    c.extend_from_slice(&trace_off.to_le_bytes());
    // add esp, 28 (cdecl caller cleanup)
    c.extend_from_slice(&[0x83, 0xc4, 28]);

    // gi->cvar("sv_gravity", "800", 0)
    push_imm32(&mut c, 0);
    push_imm32(&mut c, val1_va);
    push_imm32(&mut c, name_va);
    c.extend_from_slice(&[0xff, 0x93]);
    c.extend_from_slice(&cvar_off.to_le_bytes());
    c.extend_from_slice(&[0x83, 0xc4, 12]);
    // mov [cvar_slot_va], eax
    c.push(0xa3);
    c.extend_from_slice(&cvar_slot_va.to_le_bytes());

    // gi->cvar_set("sv_gravity", "450")
    push_imm32(&mut c, val2_va);
    push_imm32(&mut c, name_va);
    c.extend_from_slice(&[0xff, 0x93]);
    c.extend_from_slice(&cvar_set_off.to_le_bytes());
    c.extend_from_slice(&[0x83, 0xc4, 8]);
    c.push(0xc3); // ret
    text[0x40..0x40 + c.len()].copy_from_slice(&c);

    let pe = build_synthetic_q2_pe(false, base as u64, &text, &data, &[]);
    assert_eq!(detect_guest_module_format(&pe), GuestModuleFormat::Pe32);

    let mut host = EmulatedQ2DllHost::load("gamex86.dll", &pe, 200_000).expect("load PE32");
    assert_eq!(host.edition(), EmulatedQ2Edition::ClassicApi3);
    host.init().expect("classic Init");

    // Verify full 56-byte Classic trace_t was written (zero 0xAA poison left,
    // including `ent` at 52..56, and guard byte 0x55 intact).
    let tr_bytes = host.read_bytes(trace_buf_va as u64, 60).unwrap();
    assert_eq!(i32::from_le_bytes(tr_bytes[0..4].try_into().unwrap()), 0);
    assert_eq!(i32::from_le_bytes(tr_bytes[4..8].try_into().unwrap()), 0);
    assert_eq!(f32::from_le_bytes(tr_bytes[8..12].try_into().unwrap()), 1.0);
    assert_eq!(
        f32::from_le_bytes(tr_bytes[12..16].try_into().unwrap()),
        12.5
    );
    assert_eq!(
        f32::from_le_bytes(tr_bytes[16..20].try_into().unwrap()),
        -34.25
    );
    assert_eq!(
        f32::from_le_bytes(tr_bytes[20..24].try_into().unwrap()),
        56.0
    );
    assert!(
        tr_bytes[24..56].iter().all(|&b| b == 0),
        "bytes 24..56 (incl. ent at 52..56) must be cleanly zeroed: {:?}",
        &tr_bytes[24..56]
    );
    assert_eq!(&tr_bytes[56..60], &[0x55; 4]);

    let cvar_ptr = host.read_u32(cvar_slot_va as u64).unwrap() as u64;
    assert_ne!(cvar_ptr, 0);
    let cvar_bytes = host.read_bytes(cvar_ptr, 28).unwrap();
    assert_eq!(
        i32::from_le_bytes(cvar_bytes[16..20].try_into().unwrap()),
        1
    );
    assert_eq!(
        f32::from_le_bytes(cvar_bytes[20..24].try_into().unwrap()),
        450.0
    );
}

#[test]
fn emulated_rerelease_pe64_high_base_writes_96_byte_trace_and_cvar_counters() {
    // High PE32+ preferred base (0x1_8000_0000 = 6.44 GiB): must map sparsely
    // without contiguous multi-GB allocation!
    let preferred_base: u64 = 0x0000_0001_8000_0000;

    let imp_entries = game_imports();
    let imp_names: Vec<&str> = imp_entries.iter().map(|e| e.name).collect();
    let imp_layout = import_table_layout("game", &imp_names);
    let trace_off = field_offset(&imp_layout, "trace").unwrap() as u32;
    let clip_off = field_offset(&imp_layout, "clip").unwrap() as u32;
    let cvar_off = field_offset(&imp_layout, "cvar").unwrap() as u32;
    let cvar_set_off = field_offset(&imp_layout, "cvar_set").unwrap() as u32;
    let cvar_forceset_off = field_offset(&imp_layout, "cvar_forceset").unwrap() as u32;

    let exp_entries = game_exports();
    let exp_names: Vec<&str> = exp_entries.iter().map(|e| e.name).collect();
    let exp_layout = export_table_layout("game", &exp_names);
    let init_export_off = field_offset(&exp_layout, "Init").unwrap();

    // `.data` layout (RVA 0x2000):
    //   0x000..0x180: game_export_t (with Init pointer at +init_export_off, relocated via DIR64!)
    //   0x200..0x208: saved `gi` pointer
    //   0x210..0x21c: start vec3 [0, 0, 0]
    //   0x220..0x22c: end vec3 [99.5, -14.25, 256.0]
    //   0x240..0x2a0: 96-byte trace_t buffer (pre-poisoned with 0xCC!)
    //   0x2a0..0x2a8: guard bytes (0x55)
    //   0x2c0..0x320: 96-byte clip trace_t buffer (pre-poisoned with 0xDD!)
    //   0x320..0x328: guard bytes (0x66)
    //   0x340..0x348: saved cvar_t* pointer
    //   0x350..0x360: snapshot of (modified_count, integer) after cvar(), cvar_set("420"), cvar_set("420"), cvar_forceset("-7.9")
    //   0x380..0x390: "sv_gravity\0"
    //   0x390..0x3a0: "800\0"
    //   0x3a0..0x3b0: "420\0"
    //   0x3b0..0x3c0: "-7.9\0"
    let init_rva: u32 = 0x1040;
    let mut data = vec![0u8; 0x400];
    data[0..4].copy_from_slice(&Q2_RERELEASE_API_VERSION.to_le_bytes());
    data[init_export_off..init_export_off + 8]
        .copy_from_slice(&(preferred_base + init_rva as u64).to_le_bytes());
    data[0x220..0x224].copy_from_slice(&99.5f32.to_le_bytes());
    data[0x224..0x228].copy_from_slice(&(-14.25f32).to_le_bytes());
    data[0x228..0x22c].copy_from_slice(&256.0f32.to_le_bytes());
    data[0x240..0x2a0].fill(0xCC);
    data[0x2a0..0x2a8].fill(0x55);
    data[0x2c0..0x320].fill(0xDD);
    data[0x320..0x328].fill(0x66);
    data[0x380..0x38b].copy_from_slice(b"sv_gravity\0");
    data[0x390..0x394].copy_from_slice(b"800\0");
    data[0x3a0..0x3a4].copy_from_slice(b"420\0");
    data[0x3b0..0x3b5].copy_from_slice(b"-7.9\0");

    // Build x86-64 code using instructions supported by `X64Cpu` (`mov reg, imm64`,
    // `xor`/`or`/`add`/`sub`, `lodsq`/`stosq`/`lodsd`/`stosd`, `push`/`pop`, `call reg`,
    // `jmp reg`), with `IMAGE_REL_BASED_DIR64` relocations on every 64-bit address so
    // the exact same PE64 runs both at 0x1_8000_0000 and when rebased to 0x2_4000_0000!
    let mut text = vec![0x90u8; 0x600];
    let mut reloc_rvas: Vec<u32> = vec![0x2000 + init_export_off as u32];

    let emit_mov_imm_addr =
        |buf: &mut Vec<u8>, relocs: &mut Vec<u32>, fn_rva: u32, reg: u8, target_rva: u32| {
            let rex = 0x48 | (reg >> 3);
            buf.push(rex);
            buf.push(0xb8 + (reg & 7));
            relocs.push(fn_rva + buf.len() as u32);
            buf.extend_from_slice(&(preferred_base + target_rva as u64).to_le_bytes());
        };
    let emit_mov_imm64 = |buf: &mut Vec<u8>, reg: u8, val: u64| {
        let rex = 0x48 | (reg >> 3);
        buf.push(rex);
        buf.push(0xb8 + (reg & 7));
        buf.extend_from_slice(&val.to_le_bytes());
    };
    let emit_mov_reg_reg = |buf: &mut Vec<u8>, dst: u8, src: u8| {
        let rex_z = 0x48 | ((dst >> 3) << 2) | (dst >> 3);
        buf.extend_from_slice(&[rex_z, 0x31, 0xc0 | ((dst & 7) << 3) | (dst & 7)]);
        let rex_o = 0x48 | ((src >> 3) << 2) | (dst >> 3);
        buf.extend_from_slice(&[rex_o, 0x09, 0xc0 | ((src & 7) << 3) | (dst & 7)]);
    };
    let emit_add_reg_imm32 = |buf: &mut Vec<u8>, reg: u8, imm: u32| {
        let rex = 0x48 | (reg >> 3);
        buf.extend_from_slice(&[rex, 0x81, 0xc0 | (reg & 7)]);
        buf.extend_from_slice(&imm.to_le_bytes());
    };
    let emit_ret = |buf: &mut Vec<u8>| {
        buf.extend_from_slice(&[0x41, 0x5b, 0x49, 0xff, 0xe3]); // pop r11; jmp r11 (64-bit)
    };

    // 0x1000 GetGameAPI(rcx = gi): store rcx -> [0x2200], return rax = 0x2000
    let mut g = Vec::new();
    g.push(0x57); // push rdi
    emit_mov_reg_reg(&mut g, 0, 1); // rax = rcx (gi)
    emit_mov_imm_addr(&mut g, &mut reloc_rvas, 0x1000, 7, 0x2200); // rdi = &gi_slot
    g.extend_from_slice(&[0x48, 0xab]); // stosq: [rdi] = rax
    emit_mov_imm_addr(&mut g, &mut reloc_rvas, 0x1000, 0, 0x2000); // rax = &game_export_t
    g.push(0x5f); // pop rdi
    emit_ret(&mut g);
    text[0..g.len()].copy_from_slice(&g);

    // 0x1040 Init(): Win64 ABI (RCX, RDX, R8, R9, [rsp+0x20], [rsp+0x28], [rsp+0x30])
    let mut c = Vec::new();
    c.extend_from_slice(&[0x53, 0x56, 0x57]); // push rbx; push rsi; push rdi
    emit_mov_imm_addr(&mut c, &mut reloc_rvas, init_rva, 6, 0x2200); // rsi = &gi_slot
    c.extend_from_slice(&[0x48, 0xad]); // lodsq -> rax = gi
    emit_mov_reg_reg(&mut c, 3, 0); // rbx = gi

    let emit_load_gi_fn = |buf: &mut Vec<u8>, slot_off: u32| {
        emit_mov_reg_reg(buf, 6, 3); // rsi = rbx
        emit_add_reg_imm32(buf, 6, slot_off);
        buf.extend_from_slice(&[0x48, 0xad]); // lodsq -> rax = [rbx + slot_off]
    };

    // 1) gi->trace(sret=0x2240, start=0x2210, mins=0, maxs=0, end=0x2220, passent=0, mask=1)
    emit_mov_imm64(&mut c, 0, 0);
    c.push(0x50); // alignment pad
    emit_mov_imm64(&mut c, 0, 1);
    c.push(0x50); // [rsp+0x30] = mask (1)
    emit_mov_imm64(&mut c, 0, 0);
    c.push(0x50); // [rsp+0x28] = passent (0)
    emit_mov_imm_addr(&mut c, &mut reloc_rvas, init_rva, 0, 0x2220);
    c.push(0x50); // [rsp+0x20] = end (0x2220)
    c.extend_from_slice(&[0x48, 0x83, 0xec, 0x20]); // sub rsp, 0x20 (shadow space)
    emit_mov_imm_addr(&mut c, &mut reloc_rvas, init_rva, 1, 0x2240); // rcx = sret
    emit_mov_imm_addr(&mut c, &mut reloc_rvas, init_rva, 2, 0x2210); // rdx = start
    emit_mov_imm64(&mut c, 8, 0); // r8 = mins (NULL)
    emit_mov_imm64(&mut c, 9, 0); // r9 = maxs (NULL)
    emit_load_gi_fn(&mut c, trace_off);
    c.extend_from_slice(&[0x48, 0xff, 0xd0]); // call rax (64-bit)
    c.extend_from_slice(&[0x48, 0x83, 0xc4, 0x40]); // add rsp, 0x40

    // 2) gi->clip(sret=0x22c0, ent=0, start=0x2210, mins=0, maxs=0, end=0x2220, mask=1)
    emit_mov_imm64(&mut c, 0, 0);
    c.push(0x50); // alignment pad
    emit_mov_imm64(&mut c, 0, 1);
    c.push(0x50); // [rsp+0x30] = mask (1)
    emit_mov_imm_addr(&mut c, &mut reloc_rvas, init_rva, 0, 0x2220);
    c.push(0x50); // [rsp+0x28] = end (arg5!)
    emit_mov_imm64(&mut c, 0, 0);
    c.push(0x50); // [rsp+0x20] = maxs (NULL)
    c.extend_from_slice(&[0x48, 0x83, 0xec, 0x20]); // sub rsp, 0x20
    emit_mov_imm_addr(&mut c, &mut reloc_rvas, init_rva, 1, 0x22c0); // rcx = sret
    emit_mov_imm64(&mut c, 2, 0); // rdx = entity (NULL)
    emit_mov_imm_addr(&mut c, &mut reloc_rvas, init_rva, 8, 0x2210); // r8 = start
    emit_mov_imm64(&mut c, 9, 0); // r9 = mins (NULL)
    emit_load_gi_fn(&mut c, clip_off);
    c.extend_from_slice(&[0x48, 0xff, 0xd0]); // call rax (64-bit)
    c.extend_from_slice(&[0x48, 0x83, 0xc4, 0x40]); // add rsp, 0x40

    let emit_snap_cvar =
        |buf: &mut Vec<u8>, relocs: &mut Vec<u32>, snap_rva: u32, also_integer: bool| {
            emit_mov_reg_reg(buf, 6, 0); // rsi = cvar_ptr
            emit_mov_imm_addr(buf, relocs, init_rva, 7, snap_rva); // rdi = &snap
            emit_add_reg_imm32(buf, 6, 28); // rsi = cvar_ptr + 28 (modified_count)
            buf.push(0xad); // lodsd -> eax = modified_count (rsi = +32)
            buf.push(0xab); // stosd -> [snap] = modified_count
            if also_integer {
                emit_add_reg_imm32(buf, 6, 16); // rsi = cvar_ptr + 48 (integer)
                buf.push(0xad); // lodsd -> eax = integer
                buf.push(0xab); // stosd -> [snap+4] = integer
            }
        };

    // 3) gi->cvar("sv_gravity", "800", 0) -> save ptr to 0x2340, snapshot to 0x2350
    c.extend_from_slice(&[0x48, 0x83, 0xec, 0x20]);
    emit_mov_imm_addr(&mut c, &mut reloc_rvas, init_rva, 1, 0x2380);
    emit_mov_imm_addr(&mut c, &mut reloc_rvas, init_rva, 2, 0x2390);
    emit_mov_imm64(&mut c, 8, 0);
    emit_load_gi_fn(&mut c, cvar_off);
    c.extend_from_slice(&[0x48, 0xff, 0xd0]);
    c.extend_from_slice(&[0x48, 0x83, 0xc4, 0x20]);
    emit_mov_imm_addr(&mut c, &mut reloc_rvas, init_rva, 7, 0x2340);
    c.extend_from_slice(&[0x48, 0xab]); // stosq -> [0x2340] = cvar_ptr
    emit_snap_cvar(&mut c, &mut reloc_rvas, 0x2350, true);

    // 4) gi->cvar_set("sv_gravity", "420") -> expect modified_count == 2, integer == 420
    c.extend_from_slice(&[0x48, 0x83, 0xec, 0x20]);
    emit_mov_imm_addr(&mut c, &mut reloc_rvas, init_rva, 1, 0x2380);
    emit_mov_imm_addr(&mut c, &mut reloc_rvas, init_rva, 2, 0x23a0);
    emit_load_gi_fn(&mut c, cvar_set_off);
    c.extend_from_slice(&[0x48, 0xff, 0xd0]);
    c.extend_from_slice(&[0x48, 0x83, 0xc4, 0x20]);
    emit_snap_cvar(&mut c, &mut reloc_rvas, 0x2358, true);

    // 5) gi->cvar_set("sv_gravity", "420") unchanged -> still modified_count == 2
    c.extend_from_slice(&[0x48, 0x83, 0xec, 0x20]);
    emit_mov_imm_addr(&mut c, &mut reloc_rvas, init_rva, 1, 0x2380);
    emit_mov_imm_addr(&mut c, &mut reloc_rvas, init_rva, 2, 0x23a0);
    emit_load_gi_fn(&mut c, cvar_set_off);
    c.extend_from_slice(&[0x48, 0xff, 0xd0]);
    c.extend_from_slice(&[0x48, 0x83, 0xc4, 0x20]);
    emit_snap_cvar(&mut c, &mut reloc_rvas, 0x2360, false);

    // 6) gi->cvar_forceset("sv_gravity", "-7.9") -> modified_count == 3, integer == -7
    c.extend_from_slice(&[0x48, 0x83, 0xec, 0x20]);
    emit_mov_imm_addr(&mut c, &mut reloc_rvas, init_rva, 1, 0x2380);
    emit_mov_imm_addr(&mut c, &mut reloc_rvas, init_rva, 2, 0x23b0);
    emit_load_gi_fn(&mut c, cvar_forceset_off);
    c.extend_from_slice(&[0x48, 0xff, 0xd0]);
    c.extend_from_slice(&[0x48, 0x83, 0xc4, 0x20]);

    c.extend_from_slice(&[0x5f, 0x5e, 0x5b]); // pop rdi; pop rsi; pop rbx
    emit_ret(&mut c);
    text[0x40..0x40 + c.len()].copy_from_slice(&c);

    let pe64 = build_synthetic_q2_pe(true, preferred_base, &text, &data, &reloc_rvas);
    assert_eq!(detect_guest_module_format(&pe64), GuestModuleFormat::Pe64);

    // Verify both preferred high base (0x1_8000_0000) AND rebased high base (0x2_4000_0000).
    for rebase in [None, Some(0x0000_0002_4000_0000u64)] {
        let mut host = EmulatedQ2DllHost::load_with_base("game_x64.dll", &pe64, rebase, 400_000)
            .expect("load high-base PE64");
        let actual_base = rebase.unwrap_or(preferred_base);
        assert_eq!(host.edition(), EmulatedQ2Edition::RereleaseApi2023);
        assert_eq!(host.image_base(), actual_base);
        host.init().expect("rerelease Init");

        // Verify both `trace` and `clip` wrote the exact 96-byte Rerelease trace_t
        // (zero poison bytes left anywhere in 0..96, guard bytes untouched).
        for (buf_rva, guard) in [(0x2240u64, 0x55u8), (0x22c0u64, 0x66u8)] {
            let bytes = host.read_bytes(actual_base + buf_rva, 104).unwrap();
            assert_eq!(bytes[0], 0); // allsolid bool
            assert_eq!(bytes[1], 0); // startsolid bool
            assert_eq!(&bytes[2..4], &[0, 0]);
            assert_eq!(f32::from_le_bytes(bytes[4..8].try_into().unwrap()), 1.0);
            assert_eq!(f32::from_le_bytes(bytes[8..12].try_into().unwrap()), 99.5);
            assert_eq!(
                f32::from_le_bytes(bytes[12..16].try_into().unwrap()),
                -14.25
            );
            assert_eq!(f32::from_le_bytes(bytes[16..20].try_into().unwrap()), 256.0);
            assert!(
                bytes[20..96].iter().all(|&b| b == 0),
                "bytes 20..96 (plane/surface/contents/ent/plane2/surface2) must have zero uninitialized poison"
            );
            assert_eq!(&bytes[96..104], &[guard; 8]);
        }

        // Verify cvar modified_count & integer progression (1 -> 2 -> 2 -> 3).
        let snaps = host.read_bytes(actual_base + 0x2350, 20).unwrap();
        assert_eq!(i32::from_le_bytes(snaps[0..4].try_into().unwrap()), 1); // init modified_count
        assert_eq!(i32::from_le_bytes(snaps[4..8].try_into().unwrap()), 800); // init integer
        assert_eq!(i32::from_le_bytes(snaps[8..12].try_into().unwrap()), 2); // after cvar_set("420")
        assert_eq!(i32::from_le_bytes(snaps[12..16].try_into().unwrap()), 420);
        assert_eq!(i32::from_le_bytes(snaps[16..20].try_into().unwrap()), 2); // unchanged cvar_set

        let cvar_ptr = host.read_u64(actual_base + 0x2340).unwrap();
        let cvar_rec = host.read_bytes(cvar_ptr, 56).unwrap();
        assert_eq!(i32::from_le_bytes(cvar_rec[28..32].try_into().unwrap()), 3);
        assert_eq!(
            f32::from_le_bytes(cvar_rec[32..36].try_into().unwrap()),
            -7.9
        );
        assert_eq!(i32::from_le_bytes(cvar_rec[48..52].try_into().unwrap()), -7);
    }
}

// ---------------------------------------------------------------------------
// 3. Sparse high-base PE64 mapping, DIR64 rebasing & magic format dispatch
// ---------------------------------------------------------------------------

#[test]
fn sparse_high_base_pe64_maps_and_rebases_without_multi_gb_allocation() {
    let preferred_base: u64 = 0x0000_0001_8000_0000;
    let target_val = preferred_base + 0x1020;
    let mut data = vec![0u8; 0x200];
    data[0x10..0x18].copy_from_slice(&target_val.to_le_bytes());

    let pe64 = build_synthetic_q2_pe(true, preferred_base, &[0xc3], &data, &[0x2010]);
    let parsed = parse_pe_full(&pe64).expect("parse PE64");
    assert!(parsed.is_64bit);
    assert_eq!(parsed.preferred_base, preferred_base);
    assert_eq!(parsed.image_size, 0x5000);

    // Map sparsely at preferred high base (0x1_8000_0000): backing storage is only ~20 KiB.
    let mut sparse = SparseGuestMemory::new("pe64-high".to_string(), 8, None);
    let mapped = map_pe_into_sparse_memory(&pe64, &mut sparse, None, None).expect("sparse map");
    assert_eq!(mapped.base, preferred_base);
    assert!(mapped.image.len() <= 0x1_0000);
    let total_mapped_bytes: usize = sparse.mappings().iter().map(|m| m.byte_length).sum();
    assert!(total_mapped_bytes <= 0x1_0000);
    let slot_addr = sparse.pointer(preferred_base + 0x2010).unwrap().unwrap();
    let raw = sparse
        .copy(slot_addr, 8)
        .expect("read DIR64 slot at 0x1_8000_2010");
    assert_eq!(u64::from_le_bytes(raw.try_into().unwrap()), target_val);

    // Rebase via DIR64 relocations to 0x0000_0003_0000_0000.
    let new_base: u64 = 0x0000_0003_0000_0000;
    let mut sparse_rebased = SparseGuestMemory::new("pe64-rebased".to_string(), 8, None);
    let rebased = map_pe_into_sparse_memory(&pe64, &mut sparse_rebased, Some(new_base), None)
        .expect("rebase");
    assert_eq!(rebased.base, new_base);
    let rebased_addr = sparse_rebased.pointer(new_base + 0x2010).unwrap().unwrap();
    let relocated = sparse_rebased
        .copy(rebased_addr, 8)
        .expect("read relocated DIR64 slot");
    assert_eq!(
        u64::from_le_bytes(relocated.try_into().unwrap()),
        new_base + 0x1020
    );

    // `map_pe_image_full` directly also never allocates `0..preferred_base`.
    let direct = map_pe_image_full(&pe64, None, None).expect("direct map");
    assert_eq!(direct.base, preferred_base);
    assert_eq!(direct.image.len(), 0x5000);
}

#[test]
fn detect_guest_module_format_classifies_all_formats_and_emulated_host_rejects_elf() {
    // QuakeC progs.dat (PROG_VERSION = 6, 60-byte dprograms_t header)
    let mut qc = vec![0u8; 60];
    qc[0..4].copy_from_slice(&QUAKEC_PROG_VERSION.to_le_bytes());
    assert_eq!(
        detect_guest_module_format(&qc),
        GuestModuleFormat::QuakeCProgs
    );
    assert_eq!(
        detect_guest_module_format(&qc[..16]),
        GuestModuleFormat::Unknown
    );

    // QVM (VM_MAGIC and VM_MAGIC_VER2)
    assert_eq!(
        detect_guest_module_format(&QVM_MAGIC.to_le_bytes()),
        GuestModuleFormat::Qvm
    );
    assert_eq!(
        detect_guest_module_format(&QVM_MAGIC_VER2.to_le_bytes()),
        GuestModuleFormat::Qvm
    );

    // ELF32 & ELF64
    let elf32 = [0x7f, b'E', b'L', b'F', 1, 1, 1, 0];
    let elf64 = [0x7f, b'E', b'L', b'F', 2, 1, 1, 0];
    assert_eq!(detect_guest_module_format(&elf32), GuestModuleFormat::Elf32);
    assert_eq!(detect_guest_module_format(&elf64), GuestModuleFormat::Elf64);

    // PE32 & PE64
    let pe32 = build_synthetic_q2_pe(false, 0x1000_0000, &[0xc3], &[0; 16], &[]);
    let pe64 = build_synthetic_q2_pe(true, 0x1_8000_0000, &[0xc3], &[0; 16], &[]);
    assert_eq!(detect_guest_module_format(&pe32), GuestModuleFormat::Pe32);
    assert_eq!(detect_guest_module_format(&pe64), GuestModuleFormat::Pe64);

    // Unknown
    assert_eq!(detect_guest_module_format(&[]), GuestModuleFormat::Unknown);
    assert_eq!(
        detect_guest_module_format(b"MZtruncated"),
        GuestModuleFormat::Unknown
    );
    assert_eq!(
        detect_guest_module_format(&[0xde, 0xad, 0xbe, 0xef]),
        GuestModuleFormat::Unknown
    );

    // EmulatedQ2DllHost rejects ELF `.so` cleanly by magic (pointing to ELF loaders).
    let err = EmulatedQ2DllHost::load("game.so", &elf64, 10_000)
        .err()
        .expect("ELF must not load as PE");
    assert!(
        err.contains("ELF"),
        "expected ELF dispatch error, got: {err}"
    );
}

// ---------------------------------------------------------------------------
// 4. Exact 162-entry `bytedirs` table (`quake-2/client/anorms.h` / `common.c`)
// ---------------------------------------------------------------------------

#[test]
fn q2_bytedirs_table_matches_anorms_162_and_round_trips() {
    assert_eq!(NUMVERTEXNORMALS, 162);
    assert_eq!(Q2_BYTEDIRS.len(), 162);

    // Exact boundary entries from `quake-2/client/anorms.h`.
    assert_eq!(Q2_BYTEDIRS[0], [-0.525731, 0.000000, 0.850651]);
    assert_eq!(Q2_BYTEDIRS[1], [-0.442863, 0.238856, 0.864188]);
    assert_eq!(Q2_BYTEDIRS[161], [-0.688191, -0.587785, -0.425325]);

    // Every normal in the 162-entry table is unit-length and maps back to itself.
    for (idx, n) in Q2_BYTEDIRS.iter().enumerate() {
        let len_sq = n[0] * n[0] + n[1] * n[1] + n[2] * n[2];
        assert!(
            (len_sq - 1.0).abs() < 1e-3,
            "bytedirs[{idx}] not unit length: {len_sq}"
        );
        let dir = Vec3 {
            x: n[0],
            y: n[1],
            z: n[2],
        };
        assert_eq!(best_dir_byte(dir), idx as u8);
        assert_eq!(byte_to_dir(idx as u8).unwrap(), dir);
    }

    // Non-cardinal directions emit authentic indices outside the old 1..=6 stub.
    let diag = best_dir_byte(Vec3 {
        x: -0.688191,
        y: -0.587785,
        z: -0.425325,
    });
    assert_eq!(diag, 161);
    assert!(byte_to_dir(162).is_err());

    // `SizeBuf::msg_write_dir` emits 0 for None and zero vector, and the exact
    // 162-table index for arbitrary normals.
    let mut sb = SizeBuf::new(16);
    sb.msg_write_dir(None).unwrap();
    sb.msg_write_dir(Some(Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    }))
    .unwrap();
    sb.msg_write_dir(Some(Vec3 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    }))
    .unwrap();
    sb.msg_write_dir(Some(Vec3 {
        x: -0.688191,
        y: -0.587785,
        z: -0.425325,
    }))
    .unwrap();
    let expected_up = best_dir_byte(Vec3 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    });
    assert_eq!(sb.bytes(), &[0, 0, expected_up, 161]);
}
