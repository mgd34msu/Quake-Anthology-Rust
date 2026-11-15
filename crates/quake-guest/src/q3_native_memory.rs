// SPDX-License-Identifier: GPL-2.0-or-later
//! Native Q3 game memory views and guest services.
//! Port of `src/compat/q3/native/memory.ts` (`NativeGameMemory`,
//! `readOnlyView`) and `guest-services.ts` (`writeGuestString`,
//! `updateGuestCvar`) over the shared guest image.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod q3_native_memory;` to `lib.rs`.

/// One mapped run of the guest image: reads see the bytes; stores to a
/// read-only run fault, as a store to those pages does in the module's
/// own process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MappingRun {
    pub base: u32,
    pub byte_length: usize,
    pub read_only: bool,
}

/// The shared guest image addressed by 32-bit words.
#[derive(Clone, Debug)]
pub struct GuestImage {
    bytes: Vec<u8>,
}

impl GuestImage {
    /// A zeroed image of `byte_length` bytes.
    pub fn new(byte_length: usize) -> Self {
        Self {
            bytes: vec![0u8; byte_length],
        }
    }

    /// From raw image bytes.
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }

    fn check(&self, offset: usize, byte_length: usize) -> Result<(), String> {
        let end = offset.checked_add(byte_length);
        if end.is_none_or(|end| end > self.bytes.len()) {
            return Err(format!(
                "Native game memory range {offset}..{} exceeds the {}-byte image",
                offset.saturating_add(byte_length),
                self.bytes.len()
            ));
        }
        Ok(())
    }

    pub fn read_pointer(&self, offset: usize) -> Result<Option<u32>, String> {
        self.check(offset, 4)?;
        let value = u32::from_le_bytes(self.bytes[offset..offset + 4].try_into().unwrap());
        Ok(if value == 0 { None } else { Some(value) })
    }

    pub fn write_pointer(&mut self, offset: usize, value: Option<u32>) {
        self.check(offset, 4)
            .unwrap_or_else(|error| panic!("{error}"));
        self.bytes[offset..offset + 4].copy_from_slice(&value.unwrap_or(0).to_le_bytes());
    }

    pub fn write_pointer_wide(&mut self, offset: usize, value: Option<u64>) {
        self.check(offset, 8)
            .unwrap_or_else(|error| panic!("{error}"));
        self.bytes[offset..offset + 8].copy_from_slice(&value.unwrap_or(0).to_le_bytes());
    }

    pub fn read_int32(&self, offset: usize) -> i32 {
        self.check(offset, 4)
            .unwrap_or_else(|error| panic!("{error}"));
        i32::from_le_bytes(self.bytes[offset..offset + 4].try_into().unwrap())
    }

    pub fn write_int32(&mut self, offset: usize, value: i32) {
        self.check(offset, 4)
            .unwrap_or_else(|error| panic!("{error}"));
        self.bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    pub fn write_float32(&mut self, offset: usize, value: f32) {
        self.check(offset, 4)
            .unwrap_or_else(|error| panic!("{error}"));
        self.bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    pub fn read_bytes(&self, offset: usize, byte_length: usize) -> Result<Vec<u8>, String> {
        self.check(offset, byte_length)?;
        Ok(self.bytes[offset..offset + byte_length].to_vec())
    }

    pub fn write_bytes(&mut self, offset: usize, bytes: &[u8]) {
        self.check(offset, bytes.len())
            .unwrap_or_else(|error| panic!("{error}"));
        self.bytes[offset..offset + bytes.len()].copy_from_slice(bytes);
    }

    /// The NUL-terminated string at an offset (`readString`).
    pub fn read_string(&self, offset: usize) -> Result<String, String> {
        self.check(offset, 1)?;
        match self.bytes[offset..].iter().position(|byte| *byte == 0) {
            Some(end) => Ok(String::from_utf8_lossy(&self.bytes[offset..offset + end]).to_string()),
            None => Err("Native game string is unterminated".to_string()),
        }
    }
}

/// The NUL-terminated string at a guest offset (`readString`).
pub fn read_string_at(image: &GuestImage, offset: usize) -> Result<String, String> {
    image.read_string(offset)
}

/// `Q_strncpyz` into guest memory: at most capacity - 1 characters and
/// a terminator, the rest of the capacity zeroed.
pub fn write_guest_string(
    image: &mut GuestImage,
    address: usize,
    value: &str,
    capacity: usize,
) -> Result<(), String> {
    if capacity < 1 {
        return Err("Native string output requires positive source capacity".to_string());
    }
    image.check(address, capacity)?;
    let end = value.encode_utf16().take(capacity - 1).count();
    let mut units = value.encode_utf16();
    for index in 0..capacity {
        image.bytes[address + index] = 0;
        if index < end {
            image.bytes[address + index] = (units.next().unwrap_or(0) & 255) as u8;
        }
    }
    Ok(())
}

/// One `readVm` cvar value (`CvarValue` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct CvarValue {
    pub modification_count: i32,
    pub value: String,
    pub numeric_value: f32,
    pub integer_value: i32,
}

/// `readVm` in TS.
pub trait CvarReadVm {
    fn read_vm(&self, handle: i32) -> Option<CvarValue>;
}

/// `updateGuestCvar` in `guest-services.ts`: the `vmCvar_t` int/int/
/// float/int/char[256] layout is the same on both guest widths.
pub fn update_guest_cvar(
    image: &mut GuestImage,
    cvars: &dyn CvarReadVm,
    address: usize,
) -> Result<(), String> {
    let value = cvars.read_vm(image.read_int32(address));
    let Some(value) = value else {
        return Ok(());
    };
    if image.read_int32(address + 4) == value.modification_count {
        return Ok(());
    }
    image.check(address, 272)?;
    image.write_int32(address + 4, value.modification_count);
    if value.value.len() >= 256 {
        return Err("Cvar_Update: source value exceeds MAX_CVAR_VALUE_STRING".to_string());
    }
    write_guest_string(image, address + 16, &value.value, 256)?;
    image.write_float32(address + 8, value.numeric_value);
    image.write_int32(address + 12, value.integer_value);
    Ok(())
}

// ---------------------------------------------------------------------
// `NativeGameMemory` (`memory.ts`): pointer arguments as absolute
// 32-bit addresses in the guest process, not one-allocation offsets.
// ---------------------------------------------------------------------

/// A live span inside the image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeSpan {
    pub offset: usize,
    pub length: usize,
    pub read_only: bool,
}

/// Pointer arguments of a native i386 game module: absolute 32-bit
/// addresses in its guest process. Regions in read-only mappings are
/// copies that refuse stores.
pub struct NativeGameMemory {
    image: GuestImage,
    mappings: Vec<MappingRun>,
}

impl NativeGameMemory {
    pub fn new(image: GuestImage, mappings: Vec<MappingRun>) -> Result<Self, String> {
        for mapping in &mappings {
            let end = mapping.base as usize + mapping.byte_length;
            if mapping.byte_length == 0 || end > image.len() {
                let end = mapping.base as usize + mapping.byte_length;
                return Err(format!(
                    "Native game mapping ends at {end} outside the {}-byte image",
                    image.len()
                ));
            }
        }
        Ok(Self { image, mappings })
    }

    pub fn image(&self) -> &GuestImage {
        &self.image
    }

    pub fn image_mut(&mut self) -> &mut GuestImage {
        &mut self.image
    }

    pub fn mappings(&self) -> &[MappingRun] {
        &self.mappings
    }

    fn run_at(&self, offset: usize) -> Option<&MappingRun> {
        self.mappings.iter().find(|mapping| {
            let base = mapping.base as usize;
            offset >= base && offset < base + mapping.byte_length
        })
    }

    fn make_span(&self, offset: usize, length: usize) -> Result<NativeSpan, String> {
        if length > usize::MAX - offset {
            return Err("Native game memory length is invalid".to_string());
        }
        self.image.check(offset, length)?;
        let read_only = self
            .run_at(offset)
            .map(|mapping| mapping.read_only)
            .unwrap_or(false);
        Ok(NativeSpan {
            offset,
            length,
            read_only,
        })
    }

    /// `address(word)` in `memory.ts`: the flat address of a nonnull
    /// pointer, null for 0 or an unmapped pointer.
    pub fn address(&self, word: i32) -> Option<u32> {
        let offset = word as u32 as usize;
        if offset == 0 || self.run_at(offset).is_none() {
            None
        } else {
            Some(offset as u32)
        }
    }

    /// `pointerWord(address)` in `memory.ts`.
    pub fn pointer_word(address: Option<u32>) -> i32 {
        address.map_or(0, |offset| offset as i32)
    }

    /// `viewAt(address, length)` in `memory.ts`.
    pub fn view_at(&self, address: u32, length: usize) -> Result<NativeSpan, String> {
        self.make_span(address as usize, length)
    }

    /// `pointer(word)` in `memory.ts`: the span from the pointer to
    /// the end of its mapping.
    pub fn pointer(&self, word: i32) -> Result<Option<NativeSpan>, String> {
        let offset = word as u32 as usize;
        if offset == 0 {
            return Ok(None);
        }
        let mapping = self
            .run_at(offset)
            .ok_or_else(|| "Native game pointer is not mapped".to_string())?;
        let length = mapping.base as usize + mapping.byte_length - offset;
        Ok(Some(NativeSpan {
            offset,
            length,
            read_only: mapping.read_only,
        }))
    }

    /// `span(word, length, relativeOffset)` in `memory.ts`.
    pub fn span(
        &self,
        word: i32,
        length: usize,
        relative_offset: usize,
    ) -> Result<NativeSpan, String> {
        let base = word as u32 as usize;
        if base == 0 {
            return Err("Native game memory span requires a nonnull pointer".to_string());
        }
        self.make_span(base + relative_offset, length)
    }

    /// `view(word, length, relativeOffset)` in `memory.ts`.
    pub fn view(
        &self,
        word: i32,
        length: usize,
        relative_offset: usize,
    ) -> Result<NativeSpan, String> {
        self.span(word, length, relative_offset)
    }

    /// Bytes inside a span (`viewAt` reads see the module's bytes;
    /// read-only spans read their copy).
    pub fn span_bytes(&self, span: NativeSpan) -> &[u8] {
        &self.image.bytes()[span.offset..span.offset + span.length]
    }

    pub fn span_bytes_mut(&mut self, span: NativeSpan) -> Result<&mut [u8], String> {
        if span.read_only {
            return Err("Native module memory is read-only".to_string());
        }
        Ok(&mut self.image.bytes_mut()[span.offset..span.offset + span.length])
    }

    /// `readString(word)` in `memory.ts`.
    pub fn read_string(&self, word: i32) -> Result<String, String> {
        let offset = word as u32 as usize;
        if offset == 0 {
            return Err("Native game string requires a nonnull pointer".to_string());
        }
        self.image.read_string(offset)
    }

    /// `writeString(word, text, capacity)` in `memory.ts`:
    /// `Q_strncpyz` into guest memory.
    pub fn write_string(&mut self, word: i32, text: &str, capacity: usize) -> Result<(), String> {
        let offset = word as u32 as usize;
        if offset == 0 {
            return Err("Q_strncpyz: NULL dest".to_string());
        }
        if capacity < 1 {
            return Err("Q_strncpyz: destsize < 1".to_string());
        }
        let run = self.run_at(offset);
        if run.is_some_and(|mapping| mapping.read_only) {
            return Err("Native module memory is read-only".to_string());
        }
        write_guest_string(&mut self.image, offset, text, capacity)
    }

    /// `regionView(region, offset, length)` in `memory.ts`.
    pub fn region_view(
        &self,
        region: NativeSpan,
        offset: usize,
        length: usize,
    ) -> Result<NativeSpan, String> {
        if offset + length > region.length {
            return Err("Native game region view exceeds its region".to_string());
        }
        Ok(NativeSpan {
            offset: region.offset + offset,
            length,
            read_only: region.read_only,
        })
    }

    /// `regionWrite(region, bytes)` in `memory.ts`.
    pub fn region_write(&mut self, region: NativeSpan, bytes: &[u8]) -> Result<(), String> {
        let span = self.span_bytes_mut(region)?;
        if bytes.len() > span.len() {
            return Err("Native game region write exceeds its region".to_string());
        }
        span[..bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    /// `regionFill(region, start, length, value)` in `memory.ts`.
    pub fn region_fill(
        &mut self,
        region: NativeSpan,
        start: usize,
        length: usize,
        value: u8,
    ) -> Result<(), String> {
        if start + length > region.length {
            return Err("Native game region fill exceeds its region".to_string());
        }
        let span = self.span_bytes_mut(region)?;
        span[start..start + length].fill(value);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Cvars;
    impl CvarReadVm for Cvars {
        fn read_vm(&self, handle: i32) -> Option<CvarValue> {
            if handle == 1 {
                Some(CvarValue {
                    modification_count: 3,
                    value: "42".to_string(),
                    numeric_value: 42.0,
                    integer_value: 42,
                })
            } else {
                None
            }
        }
    }

    #[test]
    fn guest_string_and_cvar() {
        let mut image = GuestImage::new(1024);
        write_guest_string(&mut image, 16, "hello", 16).unwrap();
        assert_eq!(image.read_string(16).unwrap(), "hello");
        assert_eq!(image.bytes()[16 + 6], 0, "capacity is zeroed");
        assert!(write_guest_string(&mut image, 16, "x", 0).is_err());
        image.write_int32(100, 1);
        update_guest_cvar(&mut image, &Cvars, 100).unwrap();
        assert_eq!(image.read_int32(104), 3);
        assert_eq!(image.read_string(116).unwrap(), "42");
    }

    #[test]
    fn native_spans_and_read_only() {
        let image = GuestImage::new(1024);
        let mut memory = NativeGameMemory::new(
            image,
            vec![
                MappingRun {
                    base: 0,
                    byte_length: 512,
                    read_only: false,
                },
                MappingRun {
                    base: 512,
                    byte_length: 512,
                    read_only: true,
                },
            ],
        )
        .unwrap();
        assert_eq!(memory.address(0), None);
        assert_eq!(memory.address(100), Some(100));
        assert_eq!(NativeGameMemory::pointer_word(Some(100)), 100);
        assert_eq!(NativeGameMemory::pointer_word(None), 0);
        let span = memory.span(100, 16, 0).unwrap();
        assert_eq!(span.length, 16);
        let pointer = memory.pointer(600).unwrap().unwrap();
        assert!(pointer.read_only);
        assert_eq!(pointer.length, 1024 - 600);
        assert!(memory.pointer(2048).is_err());
        assert!(memory.span_bytes_mut(pointer).is_err());
        let writable = memory.span(100, 16, 4).unwrap();
        assert_eq!(writable.offset, 104);
        assert!(memory.span(0, 16, 0).is_err());
        memory.write_string(100, "hi", 8).unwrap();
        assert_eq!(memory.read_string(100).unwrap(), "hi");
        assert!(memory.write_string(0, "hi", 8).is_err());
        let region = memory.span(200, 32, 0).unwrap();
        memory.region_fill(region, 0, 4, 0xff).unwrap();
        assert_eq!(memory.span_bytes(region).iter().take(4).map(|b| *b as u16).sum::<u16>(), 0x3fc);
    }
}
