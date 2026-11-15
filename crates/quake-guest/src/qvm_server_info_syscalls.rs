// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM server information traps.
//! Port of `src/compat/qvm/server-info-syscalls.ts`
//! (`qvmServerInformationSyscall`) over game traps
//! `G_SET_CONFIGSTRING` (18), `G_GET_CONFIGSTRING` (19) and
//! `G_GET_SERVERINFO` (22).

use crate::legacy_presentation::qvm_configstring;
use crate::qvm_memory::QvmMemory;
use crate::qvm_user_command::QvmAbiProfile;

/// `QvmGameImport` values used here.
pub const G_SET_CONFIGSTRING: i32 = 18;
pub const G_GET_CONFIGSTRING: i32 = 19;
pub const G_GET_SERVERINFO: i32 = 22;

/// Server information services the traps need.
pub trait QvmServerInformationServices {
    fn abi_profile(&self) -> QvmAbiProfile;
    fn configstring_get(&self, index: usize) -> String;
    fn configstring_set(&mut self, index: usize, value: &str);
    fn info_string(&self) -> String;
}

fn profile_name(profile: QvmAbiProfile) -> &'static str {
    match profile {
        QvmAbiProfile::Modern => "q3-modern",
        QvmAbiProfile::LegacyBase => "q3-1.16n-base",
    }
}

fn word(words: &[u8], index: usize) -> i32 {
    i32::from_le_bytes(words[index * 4..index * 4 + 4].try_into().unwrap())
}

fn capacity(size: i32, operation: &str) -> Result<(), String> {
    if size < 1 {
        return Err(format!("{operation}: bufferSize == {size}"));
    }
    Ok(())
}

fn config_index(index: i32, operation: &str) -> Result<(), String> {
    if index < 0 || index >= 1024 {
        return Err(format!("{operation}: bad index {index}"));
    }
    Ok(())
}

fn write_guest_string(
    memory: &mut QvmMemory,
    word: i32,
    text: &str,
    capacity: usize,
) -> Result<(), String> {
    let Some(offset) = memory.pointer(word)? else {
        return Err("QVM string requires a nonnull pointer".to_string());
    };
    let mut buffer = vec![0u8; capacity];
    crate::qvm_memory::q_strncpyz(&mut buffer, text, capacity)?;
    memory.write_bytes(offset, &buffer)?;
    Ok(())
}

/// `qvmServerInformationSyscall`.
pub fn qvm_server_information_syscall(
    memory: &mut QvmMemory,
    code: i32,
    words: &[u8],
    services: &mut dyn QvmServerInformationServices,
) -> Result<Option<i32>, String> {
    let profile = services.abi_profile();
    match code {
        G_SET_CONFIGSTRING => {
            config_index(word(words, 1), "SV_SetConfigstring")?;
            let index = qvm_configstring(word(words, 1) as i64, profile_name(profile))? as usize;
            let value = if word(words, 2) == 0 {
                String::new()
            } else {
                memory.read_string(word(words, 2))?
            };
            services.configstring_set(index, &value);
            Ok(Some(0))
        }
        G_GET_CONFIGSTRING => {
            capacity(word(words, 3), "SV_GetConfigstring")?;
            config_index(word(words, 1), "SV_GetConfigstring")?;
            let index = qvm_configstring(word(words, 1) as i64, profile_name(profile))? as usize;
            let value = services.configstring_get(index);
            write_guest_string(
                memory,
                word(words, 2),
                &value,
                word(words, 3) as usize,
            )?;
            Ok(Some(0))
        }
        G_GET_SERVERINFO => {
            capacity(word(words, 2), "SV_GetServerinfo")?;
            let text = services.info_string();
            write_guest_string(memory, word(words, 1), &text, word(words, 2) as usize)?;
            Ok(Some(0))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Mock {
        strings: HashMap<usize, String>,
    }

    impl QvmServerInformationServices for Mock {
        fn abi_profile(&self) -> QvmAbiProfile {
            QvmAbiProfile::Modern
        }
        fn configstring_get(&self, index: usize) -> String {
            self.strings.get(&index).cloned().unwrap_or_default()
        }
        fn configstring_set(&mut self, index: usize, value: &str) {
            self.strings.insert(index, value.to_string());
        }
        fn info_string(&self) -> String {
            "\\svinfo".to_string()
        }
    }

    fn words(values: &[i32]) -> Vec<u8> {
        values.iter().flat_map(|value| value.to_le_bytes()).collect()
    }

    #[test]
    fn sets_and_gets_configstring() {
        let mut memory = QvmMemory::new(vec![0u8; 512]).unwrap();
        memory.write_bytes(16, b"hello\0").unwrap();
        let mut services = Mock {
            strings: HashMap::new(),
        };
        assert_eq!(
            qvm_server_information_syscall(
                &mut memory,
                G_SET_CONFIGSTRING,
                &words(&[0, 5, 16]),
                &mut services
            )
            .unwrap(),
            Some(0)
        );
        assert_eq!(services.configstring_get(5), "hello");
        assert_eq!(
            qvm_server_information_syscall(
                &mut memory,
                G_GET_CONFIGSTRING,
                &words(&[0, 5, 32, 8]),
                &mut services
            )
            .unwrap(),
            Some(0)
        );
        assert_eq!(&memory.bytes()[32..37], b"hello");
    }

    #[test]
    fn rejects_bad_index() {
        let mut memory = QvmMemory::new(vec![0u8; 512]).unwrap();
        let mut services = Mock {
            strings: HashMap::new(),
        };
        assert!(qvm_server_information_syscall(
            &mut memory,
            G_GET_CONFIGSTRING,
            &words(&[0, 2000, 32, 8]),
            &mut services
        )
        .is_err());
    }
}
