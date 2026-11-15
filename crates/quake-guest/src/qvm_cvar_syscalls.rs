// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM cvar traps.
//! Port of `src/compat/qvm/cvar-syscalls.ts` (`qvmCvarSyscall`):
//! cvar traps from `sv_game.c`, `cl_cgame.c` and `cl_ui.c`, plus
//! `vmCvar_t` registration/update and value formatting from
//! `qcommon/cvar.c`. Copyright (C) 1999-2005 Id Software, Inc.
//! GPL-2.0-or-later.

use quake_core::numeric::float32_to_bits;

use crate::qvm_memory::QvmMemory;

/// One cvar snapshot the traps publish.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmCvarValue {
    pub value: String,
    pub modification_count: i64,
    pub numeric_value: f32,
    pub integer_value: i32,
}

/// Cvar services the QVM traps need.
pub trait QvmCvarServices {
    fn bind_vm(&mut self, name: &str, default_value: &str, flags: i32) -> i32;
    fn read_vm(&self, handle: i32) -> Option<QvmCvarValue>;
    fn get(&self, name: &str) -> Option<QvmCvarValue>;
    fn set(&mut self, name: &str, value: &str);
    fn set_value(&mut self, name: &str, value: f32);
    fn reset(&mut self, name: &str);
    fn register(&mut self, name: &str, default_value: &str, flags: i32);
    fn info_string(&self, flags: i32) -> String;
}

fn word(words: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(words[offset..offset + 4].try_into().unwrap())
}

fn float_word(words: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(words[offset..offset + 4].try_into().unwrap())
}

fn update(pointer: i32, memory: &mut QvmMemory, cvars: &mut dyn QvmCvarServices) -> Result<(), String> {
    let (offset, _) = memory.span(pointer, 272, 0)?;
    let handle = i32::from_le_bytes(memory.bytes()[offset..offset + 4].try_into().unwrap());
    let Some(source) = cvars.read_vm(handle) else {
        return Ok(());
    };
    let modification = i32::from_le_bytes(memory.bytes()[offset + 4..offset + 8].try_into().unwrap());
    if source.modification_count == modification as i64 {
        return Ok(());
    }
    if source.value.len() > 255 {
        return Err("Cvar_Update: value exceeds MAX_CVAR_VALUE_STRING".to_string());
    }
    memory.write_i32_le(offset + 4, source.modification_count as i32)?;
    memory.write_bytes(offset + 16, &vec![0u8; 256])?;
    let mut text = vec![0u8; 256];
    text[..source.value.len()].copy_from_slice(source.value.as_bytes());
    memory.write_bytes(offset + 16, &text)?;
    memory.write_bytes(offset + 8, &source.numeric_value.to_le_bytes())?;
    memory.write_i32_le(offset + 12, source.integer_value)?;
    Ok(())
}

fn register(
    words: &[u8],
    memory: &mut QvmMemory,
    cvars: &mut dyn QvmCvarServices,
) -> Result<(), String> {
    let pointer = word(words, 4);
    let name = memory.read_string(word(words, 8))?;
    let default_value = memory.read_string(word(words, 12))?;
    let handle = cvars.bind_vm(&name, &default_value, word(words, 16));
    if memory.pointer(pointer)?.is_none() {
        return Ok(());
    }
    let (offset, _) = memory.span(pointer, 272, 0)?;
    memory.write_i32_le(offset, handle)?;
    memory.write_i32_le(offset + 4, -1)?;
    update(pointer, memory, cvars)
}

fn set_cvar(
    words: &[u8],
    memory: &mut QvmMemory,
    cvars: &mut dyn QvmCvarServices,
) -> Result<(), String> {
    let name = memory.read_string(word(words, 4))?;
    let pointer = word(words, 8);
    if memory.pointer(pointer)?.is_none() {
        cvars.reset(&name);
    } else {
        let value = memory.read_string(pointer)?;
        cvars.set(&name, &value);
    }
    Ok(())
}

fn variable_string(
    words: &[u8],
    memory: &mut QvmMemory,
    cvars: &dyn QvmCvarServices,
) -> Result<(), String> {
    let source = cvars.get(&memory.read_string(word(words, 4))?);
    let pointer = word(words, 8);
    if source.is_none() {
        let (offset, _) = memory.span(pointer, 1, 0)?;
        memory.write_bytes(offset, &[0])?;
        return Ok(());
    }
    write_guest_string(memory, pointer, &source.unwrap().value, word(words, 12) as usize)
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

/// `qvmCvarSyscall`. Null (`None`) means another service owns
/// the trap.
pub fn qvm_cvar_syscall(
    role: &str,
    words: &[u8],
    memory: &mut QvmMemory,
    cvars: &mut dyn QvmCvarServices,
) -> Result<Option<i32>, String> {
    let trap = word(words, 0);
    if role != "ui" {
        return match trap {
            3 => {
                register(words, memory, cvars)?;
                Ok(Some(0))
            }
            4 => {
                update(word(words, 4), memory, cvars)?;
                Ok(Some(0))
            }
            5 => {
                set_cvar(words, memory, cvars)?;
                Ok(Some(0))
            }
            6 => {
                if role == "cgame" {
                    variable_string(words, memory, cvars)?;
                    Ok(Some(0))
                } else {
                    let source = cvars.get(&memory.read_string(word(words, 4))?);
                    Ok(Some(source.map(|value| value.integer_value).unwrap_or(0)))
                }
            }
            7 => {
                if role == "cgame" {
                    Ok(None)
                } else {
                    variable_string(words, memory, cvars)?;
                    Ok(Some(0))
                }
            }
            _ => Ok(None),
        };
    }
    match trap {
        3 => {
            set_cvar(words, memory, cvars)?;
            Ok(Some(0))
        }
        4 => {
            let source = cvars.get(&memory.read_string(word(words, 4))?);
            Ok(Some(float32_to_bits(source.map(|value| value.numeric_value).unwrap_or(0.0)) as i32))
        }
        5 => {
            variable_string(words, memory, cvars)?;
            Ok(Some(0))
        }
        6 => {
            cvars.set_value(
                &memory.read_string(word(words, 4))?.clone(),
                float_word(words, 8),
            );
            Ok(Some(0))
        }
        7 => {
            cvars.reset(&memory.read_string(word(words, 4))?);
            Ok(Some(0))
        }
        8 => {
            let name = memory.read_string(word(words, 4))?;
            let default_value = memory.read_string(word(words, 8))?;
            cvars.register(&name, &default_value, word(words, 12));
            Ok(Some(0))
        }
        9 => {
            let text = cvars.info_string(word(words, 4));
            write_guest_string(
                memory,
                word(words, 8),
                &text,
                word(words, 12) as usize,
            )?;
            Ok(Some(0))
        }
        50 => {
            register(words, memory, cvars)?;
            Ok(Some(0))
        }
        51 => {
            update(word(words, 4), memory, cvars)?;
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
        values: HashMap<String, QvmCvarValue>,
        next: i32,
    }

    impl Mock {
        fn new() -> Self {
            Self {
                values: HashMap::new(),
                next: 0,
            }
        }
    }

    impl QvmCvarServices for Mock {
        fn bind_vm(&mut self, name: &str, default_value: &str, _flags: i32) -> i32 {
            self.next += 1;
            self.values.insert(
                name.to_string(),
                QvmCvarValue {
                    value: default_value.to_string(),
                    modification_count: 0,
                    numeric_value: 0.0,
                    integer_value: 0,
                },
            );
            self.next
        }
        fn read_vm(&self, _handle: i32) -> Option<QvmCvarValue> {
            None
        }
        fn get(&self, name: &str) -> Option<QvmCvarValue> {
            self.values.get(name).cloned()
        }
        fn set(&mut self, name: &str, value: &str) {
            if let Some(entry) = self.values.get_mut(name) {
                entry.value = value.to_string();
            }
        }
        fn set_value(&mut self, _name: &str, _value: f32) {}
        fn reset(&mut self, _name: &str) {}
        fn register(&mut self, _name: &str, _default_value: &str, _flags: i32) {}
        fn info_string(&self, _flags: i32) -> String {
            String::new()
        }
    }

    fn words(values: &[i32]) -> Vec<u8> {
        values.iter().flat_map(|value| value.to_le_bytes()).collect()
    }

    #[test]
    fn dispatches_game_traps() {
        let mut memory = QvmMemory::new(vec![0u8; 512]).unwrap();
        memory.write_bytes(16, b"sensitivity\0").unwrap();
        let mut cvars = Mock::new();
        assert_eq!(
            qvm_cvar_syscall("qagame", &words(&[999]), &mut memory, &mut cvars).unwrap(),
            None
        );
        assert_eq!(
            qvm_cvar_syscall("cgame", &words(&[7]), &mut memory, &mut cvars).unwrap(),
            None
        );
    }

    #[test]
    fn ui_reads_numeric() {
        let mut memory = QvmMemory::new(vec![0u8; 512]).unwrap();
        memory.write_bytes(1, b"com_speed\0").unwrap();
        let mut cvars = Mock::new();
        cvars.values.insert(
            "com_speed".to_string(),
            QvmCvarValue {
                value: "2.5".to_string(),
                modification_count: 1,
                numeric_value: 2.5,
                integer_value: 2,
            },
        );
        assert_eq!(
            qvm_cvar_syscall("ui", &words(&[4, 1]), &mut memory, &mut cvars).unwrap(),
            Some(2.5f32.to_bits() as i32)
        );
    }
}
