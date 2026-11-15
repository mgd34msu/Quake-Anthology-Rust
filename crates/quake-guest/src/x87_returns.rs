// SPDX-License-Identifier: GPL-2.0-or-later
//! x87 return-value helpers.
//! Port of `writeX87Return` / `readX87Return` from
//! `src/guest/floating-point/x87.ts`.

use crate::floating::{
    convert_binary, decode_binary, encode_binary, read_bits, write_bits, Rounding,
};
use crate::x87::{
    read_x87_register, set_top, top, write_x87_register, X87Error, X87State,
};

fn rounding_of(control_word: u16) -> Rounding {
    match (control_word >> 10) & 3 {
        0 => Rounding::Nearest,
        1 => Rounding::Down,
        2 => Rounding::Up,
        _ => Rounding::Zero,
    }
}

/// `writeX87Return`: push a host number as binary80 via float32/64.
pub fn write_x87_return(state: &mut X87State, value: f64, storage_width: u32) -> Result<(), X87Error> {
    let bytes: Vec<u8> = if storage_width == 32 {
        (value as f32).to_le_bytes().to_vec()
    } else {
        value.to_le_bytes().to_vec()
    };
    let bits = read_bits(&bytes);
    let decoded = decode_binary(&bits, storage_width);
    let converted = convert_binary(&decoded, crate::floating::BINARY80, rounding_of(state.control_word));
    push_x87(state, &converted.value)
}

fn push_x87(state: &mut X87State, value: &crate::floating::BinaryValue) -> Result<(), X87Error> {
    set_top(state, (top(state) + 7) & 7);
    write_x87_register(state, 0, value)
}

/// `readX87Return`: read st(0) as float32/float64.
pub fn read_x87_return(state: &mut X87State, storage_width: u32) -> Result<f64, X87Error> {
    let value = read_x87_register(state, 0)?;
    let format = match storage_width {
        32 => crate::floating::BINARY32,
        64 => crate::floating::BINARY64,
        _ => crate::floating::BINARY32,
    };
    let converted = convert_binary(&value, format, rounding_of(state.control_word));
    let bytes = write_bits(&encode_binary(&converted.value, storage_width), (storage_width / 8) as usize);
    Ok(if storage_width == 32 {
        f32::from_le_bytes(bytes[..4].try_into().unwrap()) as f64
    } else {
        f64::from_le_bytes(bytes[..8].try_into().unwrap())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn return_round_trip() {
        let mut state = X87State::default();
        write_x87_return(&mut state, 1.5, 32).unwrap();
        assert_eq!(read_x87_return(&mut state, 32).unwrap(), 1.5);
        let mut state = X87State::default();
        write_x87_return(&mut state, -2.5, 64).unwrap();
        assert_eq!(read_x87_return(&mut state, 64).unwrap(), -2.5);
    }
}