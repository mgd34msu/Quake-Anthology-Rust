// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 native guest image profile classification.
//! Port of `q3NativeProfile` from
//! `src/app/bootstrap/simulation/q3/native-guest-source.ts`: Windows
//! PE images are `q3-pe`; ELF images are `q3-elf` when they define
//! `vmMain`, and Quake Live ELF otherwise.

use crate::elf;

/// Q3 native guest image profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3NativeProfile {
    Q3Pe,
    Q3Elf,
    QuakeLiveElf,
}

impl Q3NativeProfile {
    pub fn name(self) -> &'static str {
        match self {
            Q3NativeProfile::Q3Pe => "q3-pe",
            Q3NativeProfile::Q3Elf => "q3-elf",
            Q3NativeProfile::QuakeLiveElf => "quake-live-elf",
        }
    }
}

/// `prepareQ3Native` admission: the execution profile must match
/// the image kind and the API version must be 8 or Quake Live.
pub fn prepare_q3_native_valid(
    profile: Q3NativeProfile,
    execution_profile: &str,
    api_version: i64,
) -> Result<(), String> {
    match profile {
        Q3NativeProfile::Q3Pe => {
            if execution_profile != "windows-i386" {
                return Err("Native Q3 1.32 modules require the Windows i386 profile".to_string());
            }
        }
        Q3NativeProfile::Q3Elf => {
            if execution_profile == "windows-i386" || execution_profile == "windows-x86-64" {
                return Err("Native ELF module declared a Windows profile".to_string());
            }
            if execution_profile != "linux-i386" {
                return Err("Native Q3 1.32 modules require the i386 profile".to_string());
            }
        }
        Q3NativeProfile::QuakeLiveElf => {
            if execution_profile == "windows-i386" || execution_profile == "windows-x86-64" {
                return Err("Native ELF module declared a Windows profile".to_string());
            }
        }
    }
    if profile != Q3NativeProfile::QuakeLiveElf && api_version != 8 {
        return Err("Native Q3 server games implement the 1.32 game API (version 8)".to_string());
    }
    Ok(())
}

/// `q3NativeProfile`.
pub fn q3_native_profile(bytes: &[u8]) -> Result<Q3NativeProfile, String> {
    if bytes.len() >= 2 && bytes[0] == 0x4d && bytes[1] == 0x5a {
        return Ok(Q3NativeProfile::Q3Pe);
    }

    if bytes.len() >= 4 && bytes[0] == 0x7f && bytes[1] == b'E' && bytes[2] == b'L' && bytes[3] == b'F' {
        let inspection = elf::inspect_elf(bytes)?;
        if inspection.symbols.iter().any(|symbol| symbol.name == "vmMain" && symbol.section != 0) {
            return Ok(Q3NativeProfile::Q3Elf);
        }
        return Ok(Q3NativeProfile::QuakeLiveElf);
    }

    Err("Native Q3 server game must be a Windows PE or a Linux ELF image".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn elf_with_vm_main() -> Vec<u8> {
        // ELF header (52), program header (32), then five section
        // headers (200 bytes) at offset 84. Payload sections follow
        // at 284: one .text byte, a 2-entry symbol table, string
        // tables, and the 33-byte section-name table.
        let mut bytes = vec![0u8; 361];
        bytes[0..4].copy_from_slice(&[0x7f, b'E', b'L', b'F']);
        bytes[4] = 1;
        bytes[5] = 1;
        bytes[6] = 1;
        put_u16(&mut bytes, 16, 2);
        put_u16(&mut bytes, 18, 3);
        put_u32(&mut bytes, 20, 1);
        put_u32(&mut bytes, 24, 0x8048000);
        put_u32(&mut bytes, 28, 52);
        put_u32(&mut bytes, 32, 84);
        put_u16(&mut bytes, 40, 52);
        put_u16(&mut bytes, 42, 32);
        put_u16(&mut bytes, 44, 1);
        put_u16(&mut bytes, 46, 40);
        put_u32(&mut bytes, 52, 1);
        put_u32(&mut bytes, 56, 0);
        put_u32(&mut bytes, 60, 0x8048000);
        put_u32(&mut bytes, 68, 361);
        put_u32(&mut bytes, 72, 361);

        let mut section = |index: usize, name: u32, typ: u32, flags: u32, offset: u32, size: u32, link: u32, info: u32, alignment: u32, entry_size: u32| {
            let base = 84 + index * 40;
            put_u32(&mut bytes, base, name);
            put_u32(&mut bytes, base + 4, typ);
            put_u32(&mut bytes, base + 8, flags);
            put_u32(&mut bytes, base + 12, 0x8048000 + offset);
            put_u32(&mut bytes, base + 16, offset);
            put_u32(&mut bytes, base + 20, size);
            put_u32(&mut bytes, base + 24, link);
            put_u32(&mut bytes, base + 28, info);
            put_u32(&mut bytes, base + 32, alignment);
            put_u32(&mut bytes, base + 36, entry_size);
        };
        section(1, 1, 1, 6, 284, 1, 0, 0, 1, 0);
        section(2, 7, 2, 0, 288, 32, 3, 1, 4, 16);
        section(3, 15, 3, 0, 320, 8, 0, 0, 1, 0);
        section(4, 23, 3, 0, 328, 33, 0, 0, 1, 0);
        put_u16(&mut bytes, 48, 5);
        put_u16(&mut bytes, 50, 4);
        bytes[287..288].copy_from_slice(&[0xc3]);
        put_u32(&mut bytes, 304, 1);
        put_u32(&mut bytes, 308, 0x8048000);
        put_u32(&mut bytes, 312, 1);
        bytes[316] = 0x12;
        bytes[318] = 0;
        put_u16(&mut bytes, 318, 1);
        bytes[320..328].copy_from_slice(b"\0vmMain\0");
        bytes[328..361].copy_from_slice(b"\0.text\0.symtab\0.strtab\0.shstrtab\0");
        bytes
    }

    #[test]
    fn classifies_pe() {
        assert_eq!(q3_native_profile(&[0x4d, 0x5a]).unwrap(), Q3NativeProfile::Q3Pe);
        assert_eq!(Q3NativeProfile::Q3Pe.name(), "q3-pe");
    }

    #[test]
    fn classifies_elf_with_vm_main() {
        assert_eq!(q3_native_profile(&elf_with_vm_main()).unwrap(), Q3NativeProfile::Q3Elf);
    }

    #[test]
    fn classifies_elf_without_vm_main() {
        let mut bytes = elf_with_vm_main();
        bytes[321] = b'x';
        assert_eq!(q3_native_profile(&bytes).unwrap(), Q3NativeProfile::QuakeLiveElf);
    }

    #[test]
    fn rejects_other_images() {
        assert!(q3_native_profile(b"not an image").is_err());
        assert!(q3_native_profile(&[]).is_err());
    }

    #[test]
    fn prepare_gates() {
        assert!(prepare_q3_native_valid(Q3NativeProfile::Q3Pe, "windows-i386", 8).is_ok());
        assert!(prepare_q3_native_valid(Q3NativeProfile::Q3Pe, "linux-i386", 8).is_err());
        assert!(prepare_q3_native_valid(Q3NativeProfile::Q3Elf, "linux-i386", 8).is_ok());
        assert!(prepare_q3_native_valid(Q3NativeProfile::Q3Elf, "windows-i386", 8).is_err());
        assert!(prepare_q3_native_valid(Q3NativeProfile::QuakeLiveElf, "linux-i386", 10).is_ok());
        assert!(prepare_q3_native_valid(Q3NativeProfile::Q3Elf, "linux-i386", 7).is_err());
    }
}
