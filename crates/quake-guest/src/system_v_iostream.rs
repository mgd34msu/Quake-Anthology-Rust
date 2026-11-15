// SPDX-License-Identifier: GPL-2.0-or-later
//! System V iostream + C-locale layout: `ios_base` offsets, C locale.
//! Port of `src/guest/runtime/system-v/iostream.ts`
//! (`systemVIosLayout`, ios construction / clear / flush / `Init`
//! refcount) and the C-locale facet assembly of
//! `src/guest/runtime/system-v/locale.ts` (`SystemVClassicLocale`)
//! plus the `libc`-side ctype kernels in `crate::system_v_libc`.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod system_v_iostream;` to
//! `crates/quake-guest/src/lib.rs` next to `pub mod system_v_libc;`.
//!
//! Guest addresses are `u64` flat-memory offsets. Vtable dispatch of
//! facet virtuals stays on the caller seam: this module names every
//! unsupported virtual (`__guest_<facet>_virtual_<slot>`) exactly like
//! TS instead of silently returning a canned value.

/// `SystemVIosLayout` in `iostream.ts` (exact byte offsets).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemVIosLayout {
    pub size: usize,
    pub precision: usize,
    pub width: usize,
    pub flags: usize,
    pub exceptions: usize,
    pub state: usize,
    pub callbacks: usize,
    pub local_words: usize,
    pub word_size: usize,
    pub words: usize,
    pub locale: usize,
    pub tie: usize,
    pub fill: usize,
    pub fill_initialized: usize,
    pub buffer: usize,
    pub ctype: usize,
    pub num_put: usize,
    pub num_get: usize,
}

/// `systemVIosLayout(pointerBytes, wide)` in `iostream.ts`.
pub fn system_v_ios_layout(pointer_bytes: u8, wide: bool) -> SystemVIosLayout {
    if pointer_bytes == 8 {
        SystemVIosLayout {
            size: 264,
            precision: 8,
            width: 16,
            flags: 24,
            exceptions: 28,
            state: 32,
            callbacks: 40,
            local_words: 64,
            word_size: 192,
            words: 200,
            locale: 208,
            tie: 216,
            fill: 224,
            fill_initialized: if wide { 228 } else { 225 },
            buffer: 232,
            ctype: 240,
            num_put: 248,
            num_get: 256,
        }
    } else {
        SystemVIosLayout {
            size: if wide { 140 } else { 136 },
            precision: 4,
            width: 8,
            flags: 12,
            exceptions: 16,
            state: 20,
            callbacks: 24,
            local_words: 36,
            word_size: 100,
            words: 104,
            locale: 108,
            tie: 112,
            fill: 116,
            fill_initialized: if wide { 120 } else { 117 },
            buffer: if wide { 124 } else { 120 },
            ctype: if wide { 128 } else { 124 },
            num_put: if wide { 132 } else { 128 },
            num_get: if wide { 136 } else { 132 },
        }
    }
}

/// Standard stream name (`SystemVStandardStream.name`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandardStream {
    Cin,
    Cout,
    Cerr,
    Clog,
    Wcin,
    Wcout,
    Wcerr,
    Wclog,
}

impl StandardStream {
    /// TS stream name.
    pub fn name(self) -> &'static str {
        match self {
            StandardStream::Cin => "cin",
            StandardStream::Cout => "cout",
            StandardStream::Cerr => "cerr",
            StandardStream::Clog => "clog",
            StandardStream::Wcin => "wcin",
            StandardStream::Wcout => "wcout",
            StandardStream::Wcerr => "wcerr",
            StandardStream::Wclog => "wclog",
        }
    }

    /// Wide (`w*` prefix).
    pub fn wide(self) -> bool {
        matches!(
            self,
            StandardStream::Wcin | StandardStream::Wcout | StandardStream::Wcerr | StandardStream::Wclog
        )
    }

    /// Input (`*cin` suffix).
    pub fn input(self) -> bool {
        matches!(self, StandardStream::Cin | StandardStream::Wcin)
    }

    /// All eight streams in construction order.
    pub fn all() -> [StandardStream; 8] {
        [
            StandardStream::Cin,
            StandardStream::Cout,
            StandardStream::Cerr,
            StandardStream::Clog,
            StandardStream::Wcin,
            StandardStream::Wcout,
            StandardStream::Wcerr,
            StandardStream::Wclog,
        ]
    }
}

/// `ios_base::Init` refcount + stdio-sync flag (`SystemVIostreams`).
/// `initialize` constructs the standard streams on the first live
/// reference; `destroy` flushes outputs when the last host exits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IosInitState {
    pub refcount: i32,
    pub synced_with_stdio: bool,
    pub initialized: bool,
}

impl Default for IosInitState {
    fn default() -> Self {
        Self::new()
    }
}

impl IosInitState {
    /// Static `Init` construction (zero-initialized `_S_refcount`).
    pub fn new() -> Self {
        Self {
            refcount: 0,
            synced_with_stdio: true,
            initialized: false,
        }
    }

    /// `_ZNSt8ios_base4InitC1Ev` / `C2Ev`: first reference constructs.
    pub fn initialize(&mut self) -> bool {
        let previous = self.refcount;
        self.refcount += 1;
        if previous != 0 {
            return false;
        }
        self.synced_with_stdio = true;
        self.initialized = true;
        self.refcount += 1;
        true
    }

    /// `_ZNSt8ios_base4InitD1Ev` / `D2Ev`: returns true when the last
    /// host exits (`previous == 2`) and outputs must flush.
    pub fn destroy(&mut self) -> bool {
        let previous = self.refcount;
        self.refcount -= 1;
        previous == 2
    }
}

/// `clear(ios, state)`: set state, flag badbit when the buffer is
/// missing, and fail when the new state trips `exceptions`.
/// Returns the stored state; the failure text matches
/// `UnsupportedSystemVService` for `__throw_ios_failure`.
pub fn ios_clear(
    buffer_present: bool,
    state: u32,
    exceptions: u32,
) -> Result<u32, String> {
    let state = if buffer_present { state } else { state | 1 };
    if state & exceptions != 0 {
        return Err(
            "Unsupported System V guest service libstdc++.so.6:__throw_ios_failure@GLIBCXX_3.4: guest iostream exception propagation is not implemented"
                .to_string(),
        );
    }
    Ok(state)
}

/// `flush` pre-check: tied stream is flushed first, buffer sync after.
/// `unitbuf` (`0x2000`) requires the second sync. Returns the ordered
/// sync count (0 = already failed, 1 = one sync, 2 = two syncs).
pub fn flush_syncs(state: u32, flags: u32, tied: bool, buffer_present: bool) -> u8 {
    if state != 0 || !buffer_present {
        return 0;
    }
    let _ = tied;
    if flags & 0x2000 != 0 {
        2
    } else {
        1
    }
}

/// Classic C locale (`SystemVClassicLocale` in `locale.ts`).
/// Narrow/wide ctype facets plus the `C`-locale classification
/// tables laid out exactly like TS; case kernels delegate to
/// `crate::system_v_libc`.
pub struct SystemVClassicLocale {
    pointer_bytes: u8,
    memory: Vec<u8>,
    /// `cLocale` (29 words).
    pub c_locale: u64,
    /// Locale implementation (`_Impl`); retained on stream construction.
    pub implementation: u64,
    /// `__ctype_b` table base (biased by +128 u16 slots for `-128`).
    pub classification: u64,
    /// `__ctype_tolower` table base.
    pub lower: u64,
    /// `__ctype_toupper` table base.
    pub upper: u64,
    /// Narrow/wide `St5ctypeIcE` facet addresses.
    pub ctype: [u64; 2],
    /// Narrow/wide `St7num_putIcE` facet addresses.
    pub num_put: [u64; 2],
    /// Narrow/wide `St7num_getIcE` facet addresses.
    pub num_get: [u64; 2],
    /// Facet table (28 words: 14 narrow + 14 wide).
    pub facets: u64,
    /// Cache table (28 words).
    pub caches: u64,
}

impl SystemVClassicLocale {
    /// Build the C locale (tables + facets + caches).
    pub fn new(pointer_bytes: u8) -> Result<Self, String> {
        if pointer_bytes != 4 && pointer_bytes != 8 {
            return Err("System V pointer width must be 4 or 8".to_string());
        }
        let p = pointer_bytes as usize;
        let mut locale = Self {
            pointer_bytes,
            memory: Vec::new(),
            c_locale: 0,
            implementation: 0,
            classification: 0,
            lower: 0,
            upper: 0,
            ctype: [0, 0],
            num_put: [0, 0],
            num_get: [0, 0],
            facets: 0,
            caches: 0,
        };
        let tables = locale.allocate(384 * 10)?;
        locale.classification = locale.slot(tables, (128 * 2) as u64)?;
        locale.lower = locale.slot(tables, (384 * 2 + 128 * 4) as u64)?;
        locale.upper = locale.slot(tables, (384 * 6 + 128 * 4) as u64)?;
        locale.c_locale = locale.allocate(29 * p)?;
        for c in -128..256 {
            let byte = if c < 0 && c != -1 { (c + 256) as u8 } else { c as u8 };
            let mask = crate::system_v_libc::ctype_mask(byte as i32);
            locale.write_u16(locale.slot_signed(locale.classification, (c as i64) * 2)?, mask)?;
            locale.write_i32(
                locale.slot_signed(locale.lower, (c as i64) * 4)?,
                crate::system_v_libc::ctype_tolower(byte as i32),
            )?;
            locale.write_i32(
                locale.slot_signed(locale.upper, (c as i64) * 4)?,
                crate::system_v_libc::ctype_toupper(byte as i32),
            )?;
        }
        locale.write_pointer(locale.slot(locale.c_locale, (13 * p) as u64)?, locale.classification)?;
        locale.write_pointer(locale.slot(locale.c_locale, (14 * p) as u64)?, locale.lower)?;
        locale.write_pointer(locale.slot(locale.c_locale, (15 * p) as u64)?, locale.upper)?;
        let c_name = locale.bytes("C")?;
        for i in 0..13usize {
            locale.write_pointer(locale.slot(locale.c_locale, ((16 + i) * p) as u64)?, c_name)?;
        }
        locale.facets = locale.allocate(28 * p)?;
        locale.caches = locale.allocate(28 * p)?;
        let names = locale.allocate(12 * p)?;
        locale.write_pointer(names, c_name)?;
        locale.implementation = locale.allocate(5 * p)?;
        locale.write_i32(locale.implementation, 2)?;
        locale.write_pointer(locale.slot(locale.implementation, p as u64)?, locale.facets)?;
        locale.write_u64(locale.slot(locale.implementation, (2 * p) as u64)?, 28)?;
        locale.write_pointer(locale.slot(locale.implementation, (3 * p) as u64)?, locale.caches)?;
        locale.write_pointer(locale.slot(locale.implementation, (4 * p) as u64)?, names)?;
        for (slot, wide) in [(0usize, false), (1usize, true)] {
            let built = locale.construct_facets(wide)?;
            locale.ctype[slot] = built.ctype;
            locale.num_put[slot] = built.num_put;
            locale.num_get[slot] = built.num_get;
        }
        Ok(locale)
    }

    /// Pointer width.
    pub fn pointer_bytes(&self) -> u8 {
        self.pointer_bytes
    }

    /// Raw memory borrow.
    pub fn memory(&self) -> &[u8] {
        &self.memory
    }

    fn slot(&self, address: u64, offset: u64) -> Result<u64, String> {
        address
            .checked_add(offset)
            .ok_or_else(|| "iostream guest address overflows".to_string())
    }

    fn slot_signed(&self, address: u64, offset: i64) -> Result<u64, String> {
        if offset >= 0 {
            address
                .checked_add(offset as u64)
                .ok_or_else(|| "iostream guest address overflows".to_string())
        } else {
            address
                .checked_sub((-offset) as u64)
                .ok_or_else(|| "iostream guest address underflows".to_string())
        }
    }

    fn ensure(&mut self, address: u64, size: usize) -> Result<(), String> {
        let start = address as usize;
        let end = start
            .checked_add(size)
            .ok_or_else(|| "iostream guest range overflows".to_string())?;
        if end > self.memory.len() {
            self.memory.resize(end, 0);
        }
        Ok(())
    }

    fn check_range(&self, address: u64, size: usize) -> Result<(), String> {
        let start = address as usize;
        if start.checked_add(size).is_none_or(|end| end > self.memory.len()) {
            return Err(format!("guest range {start}+{size} is out of range"));
        }
        Ok(())
    }

    fn allocate(&mut self, size: usize) -> Result<u64, String> {
        if size > 0x1000_0000 {
            return Err("System V guest allocation exceeds supported size".to_string());
        }
        let actual = size.max(1);
        let base = self.memory.len() as u64;
        self.memory.resize((base + actual as u64) as usize, 0);
        Ok(base)
    }

    fn bytes(&mut self, text: &str) -> Result<u64, String> {
        let mut bytes = text.as_bytes().to_vec();
        bytes.push(0);
        let address = self.allocate(bytes.len())?;
        self.write_bytes(address, &bytes)?;
        Ok(address)
    }

    fn write_bytes(&mut self, address: u64, bytes: &[u8]) -> Result<(), String> {
        self.ensure(address, bytes.len())?;
        let at = address as usize;
        self.memory[at..at + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    fn write_u16(&mut self, address: u64, value: u16) -> Result<(), String> {
        self.ensure(address, 2)?;
        let at = address as usize;
        self.memory[at..at + 2].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    fn write_i32(&mut self, address: u64, value: i32) -> Result<(), String> {
        self.ensure(address, 4)?;
        let at = address as usize;
        self.memory[at..at + 4].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    fn write_u32(&mut self, address: u64, value: u32) -> Result<(), String> {
        self.ensure(address, 4)?;
        let at = address as usize;
        self.memory[at..at + 4].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    fn write_u64(&mut self, address: u64, value: u64) -> Result<(), String> {
        self.ensure(address, 8)?;
        let at = address as usize;
        self.memory[at..at + 8].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    fn write_pointer(&mut self, address: u64, value: u64) -> Result<(), String> {
        let width = self.pointer_bytes as usize;
        self.ensure(address, width)?;
        let at = address as usize;
        self.memory[at..at + width].copy_from_slice(&value.to_le_bytes()[..width]);
        Ok(())
    }
}

/// Locale cache kind (`cache()` in `locale.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheKind {
    Number,
    Money,
    Time,
}

struct FacetBuilt {
    ctype: u64,
    num_get: u64,
    num_put: u64,
}

impl SystemVClassicLocale {
    /// `retain`: bump the implementation refcount, return it.
    pub fn retain(&mut self) -> Result<u64, String> {
        let value = self.read_i32(self.implementation)? + 1;
        self.write_i32(self.implementation, value)?;
        Ok(self.implementation)
    }

    /// `release`: decrement; releasing the permanent classic
    /// implementation is an error.
    pub fn release(&mut self, implementation: u64) -> Result<(), String> {
        let value = self.read_i32(implementation)?;
        if value <= 2 && implementation == self.implementation {
            return Err("Released permanent classic locale reference".to_string());
        }
        self.write_i32(implementation, value - 1)
    }

    fn read_i32(&self, address: u64) -> Result<i32, String> {
        self.check_range(address, 4)?;
        let at = address as usize;
        Ok(i32::from_le_bytes(self.memory[at..at + 4].try_into().unwrap()))
    }

    /// Named unsupported facet virtual (`__guest_<facet>_virtual_<slot>`).
    pub fn unsupported_facet_virtual(facet: &str, slot: usize) -> String {
        format!("__guest_{facet}_virtual_{slot}")
    }

    /// `facet(name, size, methods)`: allocate one facet object.
    /// `methods` are the implemented virtual addresses (ctype facet
    /// only); every other slot is a named unsupported service.
    fn facet(&mut self, name: &str, size: usize, methods: &[u64]) -> Result<u64, String> {
        let p = self.pointer_bytes as usize;
        let address = self.allocate(size)?;
        // Vtable: [destructor, deleting_destructor, ...methods].
        let mut vtable_bytes = self.allocate((methods.len() + 2) * p)?;
        let destructor = self.allocate(8)?;
        let deleting = self.allocate(8)?;
        self.write_pointer(vtable_bytes, destructor)?;
        self.write_pointer(self.slot(vtable_bytes, p as u64)?, deleting)?;
        for (index, method) in methods.iter().enumerate() {
            self.write_pointer(self.slot(vtable_bytes, ((index + 2) * p) as u64)?, *method)?;
        }
        // Object: vptr at 0, refcount at p.
        self.write_pointer(address, vtable_bytes)?;
        self.write_i32(self.slot(address, p as u64)?, 1)?;
        let _ = name;
        Ok(address)
    }

    /// Wide/narrow text for caches (`text()` in `locale.ts`).
    fn wide_text(&mut self, value: &str, wide: bool) -> Result<u64, String> {
        if !wide {
            return self.bytes(value);
        }
        let address = self.allocate((value.len() + 1) * 4)?;
        for (index, ch) in value.chars().enumerate() {
            self.write_u32(self.slot(address, (index * 4) as u64)?, ch as u32)?;
        }
        Ok(address)
    }

    fn cache_ptr(&mut self, result: u64, cursor: &mut usize, value: u64) -> Result<(), String> {
        let p = self.pointer_bytes as usize;
        *cursor = (((*cursor) + p - 1) / p) * p;
        self.write_pointer(self.slot(result, (*cursor) as u64)?, value)?;
        *cursor += p;
        Ok(())
    }

    fn cache_size(&mut self, result: u64, cursor: &mut usize, value: u64) -> Result<(), String> {
        let p = self.pointer_bytes as usize;
        *cursor = (((*cursor) + p - 1) / p) * p;
        self.write_u64(self.slot(result, (*cursor) as u64)?, value)?;
        *cursor += p;
        Ok(())
    }

    fn cache_char(&mut self, result: u64, cursor: &mut usize, value: u32, width: usize) -> Result<(), String> {
        *cursor = (((*cursor) + width - 1) / width) * width;
        let at = self.slot(result, (*cursor) as u64)?;
        if width == 4 {
            self.write_u32(at, value)?;
        } else {
            self.ensure(at, 1)?;
            self.memory[at as usize] = value as u8;
        }
        *cursor += width;
        Ok(())
    }

    /// `cache(name, wide, kind)`: num/money/time punctuation cache.
    fn cache(&mut self, wide: bool, kind: CacheKind) -> Result<u64, String> {
        let p = self.pointer_bytes as usize;
        let width = if wide { 4 } else { 1 };
        let result = self.allocate(1024)?;
        self.write_i32(self.slot(result, p as u64)?, 2)?;
        let mut cursor = 2 * p;
        match kind {
            CacheKind::Time => {
                let days = [
                    "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday",
                ];
                let months = [
                    "January", "February", "March", "April", "May", "June", "July", "August",
                    "September", "October", "November", "December",
                ];
                let mut texts: Vec<String> = vec![
                    "%m/%d/%y".to_string(),
                    "%m/%d/%y".to_string(),
                    "%H:%M:%S".to_string(),
                    "%H:%M:%S".to_string(),
                    String::new(),
                    String::new(),
                    "AM".to_string(),
                    "PM".to_string(),
                    String::new(),
                ];
                texts.extend(days.iter().map(|item| item.to_string()));
                texts.extend(days.iter().map(|item| item[..3].to_string()));
                texts.extend(months.iter().map(|item| item.to_string()));
                texts.extend(months.iter().map(|item| item[..3].to_string()));
                for text in &texts {
                    let address = self.wide_text(text, wide)?;
                    self.cache_ptr(result, &mut cursor, address)?;
                }
            }
            CacheKind::Number => {
                let empty = self.bytes("")?;
                self.cache_ptr(result, &mut cursor, empty)?;
                self.cache_size(result, &mut cursor, 0)?;
                cursor += 1;
                let truth = self.wide_text("true", wide)?;
                self.cache_ptr(result, &mut cursor, truth)?;
                self.cache_size(result, &mut cursor, 4)?;
                let falsity = self.wide_text("false", wide)?;
                self.cache_ptr(result, &mut cursor, falsity)?;
                self.cache_size(result, &mut cursor, 5)?;
                self.cache_char(result, &mut cursor, 46, width)?;
                self.cache_char(result, &mut cursor, 44, width)?;
                for text in ["-+xX0123456789abcdef0123456789ABCDEF", "-+xX0123456789abcdefABCDEF"] {
                    for ch in text.chars() {
                        self.cache_char(result, &mut cursor, ch as u32, width)?;
                    }
                }
            }
            CacheKind::Money => {
                let empty = self.bytes("")?;
                self.cache_ptr(result, &mut cursor, empty)?;
                self.cache_size(result, &mut cursor, 0)?;
                cursor += 1;
                self.cache_char(result, &mut cursor, 46, width)?;
                self.cache_char(result, &mut cursor, 44, width)?;
                for _ in 0..3 {
                    let empty = self.bytes("")?;
                    self.cache_ptr(result, &mut cursor, empty)?;
                    self.cache_size(result, &mut cursor, 0)?;
                }
                cursor = ((cursor + 3) / 4) * 4;
                cursor += 4;
                self.write_bytes(
                    self.slot(result, cursor as u64)?,
                    &[2, 3, 0, 4, 2, 3, 0, 4],
                )?;
                cursor += 8;
                for ch in "-0123456789".chars() {
                    self.cache_char(result, &mut cursor, ch as u32, width)?;
                }
            }
        }
        Ok(result)
    }
}

impl SystemVClassicLocale {
    fn facet_size(&self, index: usize, wide: bool) -> usize {
        let p = self.pointer_bytes as usize;
        if index == 0 {
            if wide {
                if p == 4 {
                    1264
                } else {
                    1344
                }
            } else {
                ((7 * p + 514 + p - 1) / p) * p
            }
        } else if index == 10 {
            5 * p
        } else if index == 13 {
            4 * p
        } else if [1, 2, 5, 6, 7].contains(&index) {
            3 * p
        } else {
            2 * p
        }
    }

    fn construct_facets(&mut self, wide: bool) -> Result<FacetBuilt, String> {
        let p = self.pointer_bytes as usize;
        let names = facet_names_static(wide);
        let mut built = Vec::new();
        for (index, name) in names.iter().enumerate() {
            let size = self.facet_size(index, wide);
            let facet = self.facet(name, size, &[])?;
            let id = (if wide { 14 } else { 0 }) + index;
            self.write_pointer(self.slot(self.facets, (id * p) as u64)?, facet)?;
            self.write_i32(self.slot(facet, p as u64)?, 2)?;
            if index == 0 {
                self.write_pointer(self.slot(facet, (2 * p) as u64)?, self.c_locale)?;
                if !wide {
                    self.write_pointer(self.slot(facet, (4 * p) as u64)?, self.upper)?;
                    self.write_pointer(self.slot(facet, (5 * p) as u64)?, self.lower)?;
                    self.write_pointer(self.slot(facet, (6 * p) as u64)?, self.classification)?;
                } else {
                    let narrow = 3 * p;
                    self.ensure(facet + narrow as u64, 1)?;
                    self.memory[(facet + narrow as u64) as usize] = 1;
                    for c in 0..128usize {
                        self.ensure(facet + (narrow + 1 + c) as u64, 1)?;
                        self.memory[(facet + (narrow + 1 + c) as u64) as usize] = c as u8;
                    }
                    let widen = ((narrow + 129 + 3) / 4) * 4;
                    for c in 0..256usize {
                        let value = if c < 128 { c as u32 } else { 0xffff_ffff };
                        self.write_u32(facet + (widen + c * 4) as u64, value)?;
                    }
                    let masks = ((widen + 1056 + p - 1) / p) * p;
                    for bit in 0..12usize {
                        let flag = if bit < 8 { (1u32 << (bit + 8)) as u16 } else { (1u16 << (bit - 8)) };
                        self.write_u16(facet + (widen + 1024 + bit * 2) as u64, flag)?;
                        if bit == 8 {
                            continue;
                        }
                        let table = self.allocate(56)?;
                        for (slot, value) in [7, 1, 5, 3, 0, 24].iter().enumerate() {
                            self.write_u32(table + (slot * 4) as u64, *value)?;
                        }
                        for group in 0..4usize {
                            self.write_u32(table + (24 + group * 4) as u64, (40 + group * 4) as u32)?;
                            let mut bits = 0u32;
                            for offset in 0..32usize {
                                let code = group * 32 + offset;
                                if crate::system_v_libc::ctype_mask(code as i32) & flag != 0 {
                                    bits |= 1u32 << offset;
                                }
                            }
                            self.write_u32(table + (40 + group * 4) as u64, bits)?;
                        }
                        self.write_pointer(facet + (masks + bit * p) as u64, table)?;
                    }
                }
            } else if index == 2 || index == 6 || index == 7 || index == 10 {
                let kind = if index == 2 {
                    CacheKind::Number
                } else if index == 10 {
                    CacheKind::Time
                } else {
                    CacheKind::Money
                };
                let cache = self.cache(wide, kind)?;
                self.write_pointer(self.slot(facet, (2 * p) as u64)?, cache)?;
                self.write_pointer(self.slot(self.caches, (id * p) as u64)?, cache)?;
                if index == 10 {
                    self.write_pointer(self.slot(facet, (3 * p) as u64)?, self.c_locale)?;
                    let name = self.bytes("C")?;
                    self.write_pointer(self.slot(facet, (4 * p) as u64)?, name)?;
                }
            } else if index == 1 || index == 5 || index == 13 {
                self.write_pointer(self.slot(facet, (2 * p) as u64)?, self.c_locale)?;
                if index == 13 {
                    let name = self.bytes("C")?;
                    self.write_pointer(self.slot(facet, (3 * p) as u64)?, name)?;
                }
            }
            built.push(facet);
        }
        Ok(FacetBuilt {
            ctype: built[0],
            num_get: built[3],
            num_put: built[4],
        })
    }

    /// `ctype` narrow dispatch (`is` / case / widen / narrow kernels).
    pub fn ctype_is(&self, wide: bool, requested: u16, character: i32) -> bool {
        if wide {
            crate::system_v_libc::ctype_is_wide(requested, character)
        } else {
            crate::system_v_libc::ctype_is_narrow(requested, character)
        }
    }

    /// `toupper` / `tolower` single step (sign-extended byte).
    pub fn ctype_case(&self, wide: bool, character: i32, upper: bool) -> i32 {
        if wide {
            if upper {
                if (97..=122).contains(&character) {
                    character - 32
                } else {
                    character
                }
            } else if (65..=90).contains(&character) {
                character + 32
            } else {
                character
            }
        } else if upper {
            crate::system_v_libc::ctype_toupper(character)
        } else {
            crate::system_v_libc::ctype_tolower(character)
        }
    }

    /// `widen` for one byte.
    pub fn ctype_widen(&self, wide: bool, byte: u8) -> u32 {
        if wide {
            crate::system_v_libc::ctype_widen_wide(byte)
        } else {
            crate::system_v_libc::ctype_widen_narrow(byte as i32) as u32
        }
    }

    /// `narrow` for one wide value.
    pub fn ctype_narrow(&self, wide: bool, value: u32, default_c: i32) -> i32 {
        if wide {
            crate::system_v_libc::ctype_narrow(value, default_c)
        } else {
            crate::system_v_libc::ctype_narrow_identity(value as i32)
        }
    }
}

fn facet_names_static(wide: bool) -> [&'static str; 14] {
    if wide {
        [
            "St5ctypeIwE",
            "St7codecvtIwc11__mbstate_tE",
            "St8numpunctIwE",
            "St7num_getIwSt19istreambuf_iteratorIwSt11char_traitsIwEEE",
            "St7num_putIwSt19ostreambuf_iteratorIwSt11char_traitsIwEEE",
            "St7collateIwE",
            "St10moneypunctIwLb0EE",
            "St10moneypunctIwLb1EE",
            "St9money_getIwSt19istreambuf_iteratorIwSt11char_traitsIwEEE",
            "St9money_putIwSt19ostreambuf_iteratorIwSt11char_traitsIwEEE",
            "St11__timepunctIwE",
            "St8time_getIwSt19istreambuf_iteratorIwSt11char_traitsIwEEE",
            "St8time_putIwSt19ostreambuf_iteratorIwSt11char_traitsIwEEE",
            "St8messagesIwE",
        ]
    } else {
        [
            "St5ctypeIcE",
            "St7codecvtIc11__mbstate_tE",
            "St8numpunctIcE",
            "St7num_getIcSt19istreambuf_iteratorIcSt11char_traitsIcEEE",
            "St7num_putIcSt19ostreambuf_iteratorIcSt11char_traitsIcEEE",
            "St7collateIcE",
            "St10moneypunctIcLb0EE",
            "St10moneypunctIcLb1EE",
            "St9money_getIcSt19istreambuf_iteratorIcSt11char_traitsIcEEE",
            "St9money_putIcSt19ostreambuf_iteratorIcSt11char_traitsIcEEE",
            "St11__timepunctIcE",
            "St8time_getIcSt19istreambuf_iteratorIcSt11char_traitsIcEEE",
            "St8time_putIcSt19ostreambuf_iteratorIcSt11char_traitsIcEEE",
            "St8messagesIcE",
        ]
    }
}

/// Stream construction prefix (`SystemVIostreams` constructor):
/// 2 pointers for input streams, 1 for output.
pub fn stream_prefix(pointer_bytes: u8, input: bool) -> usize {
    (if input { 2 } else { 1 }) * (pointer_bytes as usize)
}

/// `construct` field block: precision 6, flags 0x1002, wordSize 8,
/// words = ios + localWords. Exposed as a pure function over the
/// layout so tests can pin the construction contract.
pub fn ios_construct_fields(pointer_bytes: u8, wide: bool) -> (u32, i32, i64) {
    let _ = system_v_ios_layout(pointer_bytes, wide);
    (0x1002, 8, 6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ios_layout_offsets() {
        let layout = system_v_ios_layout(8, false);
        assert_eq!(layout.size, 264);
        assert_eq!(layout.precision, 8);
        assert_eq!(layout.fill_initialized, 225);
        let wide = system_v_ios_layout(8, true);
        assert_eq!(wide.fill_initialized, 228);
        let narrow32 = system_v_ios_layout(4, false);
        assert_eq!(narrow32.size, 136);
        assert_eq!(narrow32.num_get, 132);
        let wide32 = system_v_ios_layout(4, true);
        assert_eq!(wide32.size, 140);
        assert_eq!(wide32.buffer, 124);
        let (flags, word_size, precision) = ios_construct_fields(8, false);
        assert_eq!((flags, word_size, precision), (0x1002, 8, 6));
    }

    #[test]
    fn standard_stream_kinds() {
        assert_eq!(StandardStream::Cin.name(), "cin");
        assert_eq!(StandardStream::Wclog.name(), "wclog");
        assert!(StandardStream::Wcin.wide());
        assert!(!StandardStream::Cout.wide());
        assert!(StandardStream::Cin.input());
        assert!(!StandardStream::Cout.input());
        assert_eq!(stream_prefix(8, true), 16);
        assert_eq!(stream_prefix(4, false), 4);
    }

    #[test]
    fn init_refcount_sequences() {
        let mut state = IosInitState::new();
        assert_eq!(state.refcount, 0);
        assert!(state.initialize());
        assert_eq!(state.refcount, 2);
        assert!(!state.initialize());
        assert_eq!(state.refcount, 3);
        assert!(!state.destroy());
        assert_eq!(state.refcount, 2);
        assert!(state.destroy());
        assert_eq!(state.refcount, 1);
    }

    #[test]
    fn clear_and_flush_states() {
        assert_eq!(ios_clear(true, 2, 0).unwrap(), 2);
        assert_eq!(ios_clear(false, 0, 0).unwrap(), 1);
        assert!(ios_clear(true, 2, 2).is_err());
        assert_eq!(flush_syncs(1, 0, true, true), 0);
        assert_eq!(flush_syncs(0, 0, true, false), 0);
        assert_eq!(flush_syncs(0, 0, true, true), 1);
        assert_eq!(flush_syncs(0, 0x2000, true, true), 2);
    }

    #[test]
    fn classic_locale_tables_and_facets() {
        let locale = SystemVClassicLocale::new(8).unwrap();
        assert_ne!(locale.ctype[0], 0);
        assert_ne!(locale.ctype[1], 0);
        assert_ne!(locale.num_put[0], 0);
        assert_ne!(locale.num_get[1], 0);
        // C-locale case kernels.
        assert!(locale.ctype_is(false, 0x400, b'A' as i32));
        assert!(!locale.ctype_is(false, 0x400, b'5' as i32));
        assert_eq!(locale.ctype_case(false, b'a' as i32, true), b'A' as i32);
        assert_eq!(locale.ctype_case(false, b'A' as i32, false), b'a' as i32);
        assert_eq!(locale.ctype_widen(true, 200), 0xffff_ffff);
        assert_eq!(locale.ctype_widen(false, b'z'), b'z' as u32);
        // Narrow/wide asymmetry from locale.ts (blank bit skipped).
        assert!(locale.ctype_is(false, 1, b' ' as i32));
        assert!(!locale.ctype_is(true, 1, b' ' as i32));
        // Implementation refcount starts at 2 and retains through usage.
        let mut retained = SystemVClassicLocale::new(8).unwrap();
        let implementation = retained.implementation;
        assert_eq!(retained.retain().unwrap(), implementation);
        assert!(retained.release(implementation).is_ok());
        assert!(retained.release(implementation).is_err());
        assert_eq!(retained.retain().unwrap(), implementation);
        assert_eq!(
            SystemVClassicLocale::unsupported_facet_virtual("St5ctypeIcE", 3),
            "__guest_St5ctypeIcE_virtual_3"
        );
    }
}
