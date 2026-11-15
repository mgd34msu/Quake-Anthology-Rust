// SPDX-License-Identifier: GPL-2.0-or-later
//! RoQ audio decode.
//! Pure core of `src/media/roq-audio.ts`: RllSetupTable and RllDecode.

/// Square delta table owner.
pub struct SourceRoqAudio {
    square: [i16; 256],
}

fn parameters(size: usize, flag: u16) {
    let _ = (size, flag);
}

impl SourceRoqAudio {
    /// New uninitialized audio table.
    pub fn new() -> Self {
        SourceRoqAudio { square: [0; 256] }
    }

    /// Builds the square delta table.
    pub fn setup_table(&mut self) {
        for index in 0..128 {
            let value = (index as i32 * index as i32) as i16;
            self.square[index] = value;
            self.square[index + 128] = -value;
        }
    }

    fn delta(&self, value: u8) -> Result<i16, String> {
        let result = self.square[value as usize];
        Ok(result)
    }

    /// Mono-to-mono decode. Returns the sample count.
    pub fn decode_mono_to_mono(&self, input: &[u8], output: &mut [i16], size: usize, signed_output: bool, flag: u16) -> Result<usize, String> {
        parameters(size, flag);
        let mut previous: i32 = if signed_output { flag as i32 - 0x8000 } else { flag as i32 };
        for index in 0..size {
            let byte = *input.get(index).ok_or_else(|| "RoQ audio input is truncated".to_string())?;
            previous = (previous + self.delta(byte)? as i32) as i16 as i32;
            *output.get_mut(index).ok_or_else(|| "RoQ audio output is truncated".to_string())? = previous as i16;
        }
        Ok(size)
    }

    /// Mono-to-stereo decode. Returns the sample count.
    pub fn decode_mono_to_stereo(&self, input: &[u8], output: &mut [i16], size: usize, signed_output: bool, flag: u16) -> Result<usize, String> {
        parameters(size, flag);
        let mut previous: i32 = if signed_output { flag as i32 - 0x8000 } else { flag as i32 };
        for index in 0..size {
            let byte = *input.get(index).ok_or_else(|| "RoQ audio input is truncated".to_string())?;
            previous = (previous + self.delta(byte)? as i32) as i16 as i32;
            *output.get_mut(index * 2 + 1).ok_or_else(|| "RoQ audio output is truncated".to_string())? = previous as i16;
            *output.get_mut(index * 2).ok_or_else(|| "RoQ audio output is truncated".to_string())? = previous as i16;
        }
        Ok(size)
    }

    /// Stereo-to-stereo decode. Returns the pair count.
    pub fn decode_stereo_to_stereo(&self, input: &[u8], output: &mut [i16], size: usize, signed_output: bool, flag: u16) -> Result<usize, String> {
        parameters(size, flag);
        let mut left: i32 = (flag & 0xff00) as i32 - if signed_output { 0x8000 } else { 0 };
        let mut right: i32 = ((flag & 0xff) << 8) as i32 - if signed_output { 0x8000 } else { 0 };
        let mut index = 0;
        while index < size {
            let left_byte = *input.get(index).ok_or_else(|| "RoQ audio input is truncated".to_string())?;
            let right_byte = *input.get(index + 1).ok_or_else(|| "RoQ audio input is truncated".to_string())?;
            left = (left + self.delta(left_byte)? as i32) as i16 as i32;
            right = (right + self.delta(right_byte)? as i32) as i16 as i32;
            *output.get_mut(index).ok_or_else(|| "RoQ audio output is truncated".to_string())? = left as i16;
            *output.get_mut(index + 1).ok_or_else(|| "RoQ audio output is truncated".to_string())? = right as i16;
            index += 2;
        }
        Ok(size >> 1)
    }

    /// Stereo-to-mono decode. Returns the sample count.
    pub fn decode_stereo_to_mono(&self, input: &[u8], output: &mut [i16], size: usize, signed_output: bool, flag: u16) -> Result<usize, String> {
        parameters(size, flag);
        let mut left: i32 = (flag & 0xff00) as i32 - if signed_output { 0x8000 } else { 0 };
        let mut right: i32 = ((flag & 0xff) << 8) as i32 - if signed_output { 0x8000 } else { 0 };
        for index in 0..size {
            let left_byte = *input.get(index * 2).ok_or_else(|| "RoQ audio input is truncated".to_string())?;
            let right_byte = *input.get(index * 2 + 1).ok_or_else(|| "RoQ audio input is truncated".to_string())?;
            left = left.wrapping_add(self.delta(left_byte)? as i32);
            right = right.wrapping_add(self.delta(right_byte)? as i32);
            *output.get_mut(index).ok_or_else(|| "RoQ audio output is truncated".to_string())? = ((left + right) / 2) as i16;
        }
        Ok(size)
    }
}

impl Default for SourceRoqAudio {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_builds() {
        let mut audio = SourceRoqAudio::new();
        audio.setup_table();
        assert_eq!(audio.delta(0).unwrap(), 0);
        assert_eq!(audio.delta(1).unwrap(), 1);
        assert_eq!(audio.delta(129).unwrap(), -1);
        assert_eq!(audio.delta(255).unwrap(), -(127 * 127));
    }

    #[test]
    fn mono_integrates() {
        let mut audio = SourceRoqAudio::new();
        audio.setup_table();
        let input = [1, 1, 0, 0];
        let mut output = vec![0i16; 4];
        assert_eq!(audio.decode_mono_to_mono(&input, &mut output, 4, false, 0).unwrap(), 4);
        assert_eq!(output, vec![1, 2, 2, 2]);
        let mut stereo = vec![0i16; 8];
        audio.decode_mono_to_stereo(&input, &mut stereo, 4, false, 0).unwrap();
        assert_eq!(stereo, vec![1, 1, 2, 2, 2, 2, 2, 2]);
    }

    #[test]
    fn stereo_roundtrip() {
        let mut audio = SourceRoqAudio::new();
        audio.setup_table();
        let input = [2, 230];
        let mut output = vec![0i16; 2];
        assert_eq!(audio.decode_stereo_to_stereo(&input, &mut output, 2, false, 0).unwrap(), 1);
        assert_eq!(output, vec![4, -10404]);
        let mut mono = vec![0i16; 1];
        audio.decode_stereo_to_mono(&input, &mut mono, 1, false, 0).unwrap();
        assert_eq!(mono, vec![-5200]);
    }
}
