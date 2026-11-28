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
    pub fn decode_mono_to_mono(
        &self,
        input: &[u8],
        output: &mut [i16],
        size: usize,
        signed_output: bool,
        flag: u16,
    ) -> Result<usize, String> {
        parameters(size, flag);
        let mut previous: i32 = if signed_output {
            flag as i32 - 0x8000
        } else {
            flag as i32
        };
        for index in 0..size {
            let byte = *input
                .get(index)
                .ok_or_else(|| "RoQ audio input is truncated".to_string())?;
            previous = (previous + self.delta(byte)? as i32) as i16 as i32;
            *output
                .get_mut(index)
                .ok_or_else(|| "RoQ audio output is truncated".to_string())? = previous as i16;
        }
        Ok(size)
    }

    /// Mono-to-stereo decode. Returns the sample count.
    pub fn decode_mono_to_stereo(
        &self,
        input: &[u8],
        output: &mut [i16],
        size: usize,
        signed_output: bool,
        flag: u16,
    ) -> Result<usize, String> {
        parameters(size, flag);
        let mut previous: i32 = if signed_output {
            flag as i32 - 0x8000
        } else {
            flag as i32
        };
        for index in 0..size {
            let byte = *input
                .get(index)
                .ok_or_else(|| "RoQ audio input is truncated".to_string())?;
            previous = (previous + self.delta(byte)? as i32) as i16 as i32;
            *output
                .get_mut(index * 2 + 1)
                .ok_or_else(|| "RoQ audio output is truncated".to_string())? = previous as i16;
            *output
                .get_mut(index * 2)
                .ok_or_else(|| "RoQ audio output is truncated".to_string())? = previous as i16;
        }
        Ok(size)
    }

    /// Stereo-to-stereo decode. Returns the pair count.
    pub fn decode_stereo_to_stereo(
        &self,
        input: &[u8],
        output: &mut [i16],
        size: usize,
        signed_output: bool,
        flag: u16,
    ) -> Result<usize, String> {
        parameters(size, flag);
        let mut left: i32 = (flag & 0xff00) as i32 - if signed_output { 0x8000 } else { 0 };
        let mut right: i32 = ((flag & 0xff) << 8) as i32 - if signed_output { 0x8000 } else { 0 };
        let mut index = 0;
        while index < size {
            let left_byte = *input
                .get(index)
                .ok_or_else(|| "RoQ audio input is truncated".to_string())?;
            let right_byte = *input
                .get(index + 1)
                .ok_or_else(|| "RoQ audio input is truncated".to_string())?;
            left = (left + self.delta(left_byte)? as i32) as i16 as i32;
            right = (right + self.delta(right_byte)? as i32) as i16 as i32;
            *output
                .get_mut(index)
                .ok_or_else(|| "RoQ audio output is truncated".to_string())? = left as i16;
            *output
                .get_mut(index + 1)
                .ok_or_else(|| "RoQ audio output is truncated".to_string())? = right as i16;
            index += 2;
        }
        Ok(size >> 1)
    }

    /// Stereo-to-mono decode. Returns the sample count.
    pub fn decode_stereo_to_mono(
        &self,
        input: &[u8],
        output: &mut [i16],
        size: usize,
        signed_output: bool,
        flag: u16,
    ) -> Result<usize, String> {
        parameters(size, flag);
        let mut left: i32 = (flag & 0xff00) as i32 - if signed_output { 0x8000 } else { 0 };
        let mut right: i32 = ((flag & 0xff) << 8) as i32 - if signed_output { 0x8000 } else { 0 };
        for index in 0..size {
            let left_byte = *input
                .get(index * 2)
                .ok_or_else(|| "RoQ audio input is truncated".to_string())?;
            let right_byte = *input
                .get(index * 2 + 1)
                .ok_or_else(|| "RoQ audio input is truncated".to_string())?;
            left = left.wrapping_add(self.delta(left_byte)? as i32);
            right = right.wrapping_add(self.delta(right_byte)? as i32);
            *output
                .get_mut(index)
                .ok_or_else(|| "RoQ audio output is truncated".to_string())? =
                ((left + right) / 2) as i16;
        }
        Ok(size)
    }
}

impl Default for SourceRoqAudio {
    fn default() -> Self {
        Self::new()
    }
}
