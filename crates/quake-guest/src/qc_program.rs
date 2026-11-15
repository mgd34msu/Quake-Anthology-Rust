// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC program parse (`progs.dat`).
//! Port of `src/compat/qc/program.ts`: `QcProgram`, `QcDefinition`,
//! `QcFunction`, `QcStatement`, `QcProgramError`, `loadQcProgram`,
//! `qcByteString`, `signedQcBranch`, and `functionEnd`.
//!
//! The word-program opcode table lives on
//! `crate::qc_machine::QcOpcode::from_u16`; program functions keep
//! the signed raw `firstStatement` here and convert to the machine's
//! builtin-marked function for execution.

use crate::qc_machine::{QcField, QcFunction, QcOpcode, QcStatement};
use crate::qc_profile::QuakeCApiIdentity;

/// `crc16`: CRC-16/CCITT over statement bytes.
pub fn qc_crc16(bytes: &[u8]) -> u16 {
    let mut crc: u16 = 0xffff;
    for byte in bytes {
        crc ^= (*byte as u16) << 8;
        for _ in 0..8 {
            crc = if (crc & 0x8000) != 0 {
                ((crc << 1) ^ 0x1021) & 0xffff
            } else {
                (crc << 1) & 0xffff
            };
        }
    }
    crc
}

/// `qcByteString`: NUL-terminated string at an offset.
pub fn qc_byte_string(bytes: &[u8], offset: usize) -> Result<String, String> {
    if offset >= bytes.len() {
        return Err(format!("invalid string offset {offset}"));
    }
    let mut text = String::new();
    for cursor in offset..bytes.len() {
        let byte = bytes[cursor];
        if byte == 0 {
            return Ok(text);
        }
        text.push(byte as char);
    }
    Err(format!("unterminated string at {offset}"))
}

/// `signedQcBranch`: sign-extend a 16-bit word (32-bit JS semantics).
pub fn signed_qc_branch(word: i32) -> i32 {
    ((word << 16) >> 16) as i32
}

/// `functionEnd`: first statement one past the function, found by
/// binary search over the sorted distinct function starts.
pub fn qc_function_end(first_statement: usize, starts: &[usize], statement_count: usize) -> usize {
    let mut low = 0usize;
    let mut high = starts.len();
    while low < high {
        let middle = (low + high) >> 1;
        if starts[middle] > first_statement {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    starts.get(low).copied().unwrap_or(statement_count)
}

/// `QcValueType` in `program.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QcValueType {
    Void,
    String,
    Float,
    Vector,
    Entity,
    Field,
    Function,
    Pointer,
    Opaque,
}

impl QcValueType {
    /// The `QcValueType` string in TS.
    pub fn as_str(self) -> &'static str {
        match self {
            QcValueType::Void => "void",
            QcValueType::String => "string",
            QcValueType::Float => "float",
            QcValueType::Vector => "vector",
            QcValueType::Entity => "entity",
            QcValueType::Field => "field",
            QcValueType::Function => "function",
            QcValueType::Pointer => "pointer",
            QcValueType::Opaque => "opaque",
        }
    }

    fn from_index(index: usize) -> Self {
        match index {
            0 => QcValueType::Void,
            1 => QcValueType::String,
            2 => QcValueType::Float,
            3 => QcValueType::Vector,
            4 => QcValueType::Entity,
            5 => QcValueType::Field,
            6 => QcValueType::Function,
            7 => QcValueType::Pointer,
            _ => QcValueType::Opaque,
        }
    }
}

/// `QcDefinition` in `program.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QcDefinition {
    pub value_type: QcValueType,
    pub native_type: u16,
    pub save: bool,
    pub offset: usize,
    pub name: String,
}

/// `QcFunction` in `program.ts` (signed raw statement word).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QcProgramFunction {
    pub index: usize,
    pub first_statement: i32,
    pub parameter_start: usize,
    pub local_words: usize,
    pub name: String,
    pub file: String,
    pub parameter_sizes: Vec<usize>,
    pub named_builtin: bool,
}

/// `QcProgramError` in `program.ts` (`source: message`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QcProgramError {
    pub message: String,
    pub source: String,
}

impl QcProgramError {
    fn new(message: impl Into<String>, source: &str) -> Self {
        Self {
            message: message.into(),
            source: source.to_string(),
        }
    }
}

impl std::fmt::Display for QcProgramError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.source, self.message)
    }
}

impl std::error::Error for QcProgramError {}

/// `QcProgram` in `program.ts`.
#[derive(Clone, Debug)]
pub struct QcProgram {
    pub source: String,
    pub api: QuakeCApiIdentity,
    pub statements: Vec<QcStatement>,
    pub globals: Vec<QcDefinition>,
    pub fields: Vec<QcDefinition>,
    pub functions: Vec<QcProgramFunction>,
    pub strings: Vec<u8>,
    pub initial_globals: Vec<u8>,
    pub entity_field_words: usize,
    pub checksum: u16,
    pub digest: String,
    globals_by_name: std::collections::HashMap<String, usize>,
    fields_by_name: std::collections::HashMap<String, usize>,
    functions_by_name: std::collections::HashMap<String, usize>,
    sorted_starts: Vec<usize>,
}

impl QcProgram {
    /// `functionAt(index)` in `program.ts`.
    pub fn function_at(&self, index: usize) -> Result<&QcProgramFunction, QcProgramError> {
        if index == 0 {
            return Err(QcProgramError::new(
                format!("invalid function {index}"),
                &self.source,
            ));
        }
        self.functions.get(index).ok_or_else(|| {
            QcProgramError::new(format!("invalid function {index}"), &self.source)
        })
    }

    /// `functionNamed(name)` in `program.ts`.
    pub fn function_named(&self, name: &str) -> Result<&QcProgramFunction, QcProgramError> {
        match self.functions_by_name.get(name) {
            Some(&index) if index != 0 => Ok(&self.functions[index]),
            _ => Err(QcProgramError::new(
                format!("missing function {name}"),
                &self.source,
            )),
        }
    }

    /// `functionEnd(fn)` in `program.ts`.
    pub fn function_end(&self, first_statement: usize) -> usize {
        qc_function_end(first_statement, &self.sorted_starts, self.statements.len())
    }

    /// Global definition by name (first definition wins).
    pub fn global_definition(&self, name: &str) -> Option<&QcDefinition> {
        self.globals_by_name
            .get(name)
            .map(|&index| &self.globals[index])
    }

    /// Field definition by name (first definition wins).
    pub fn field_definition(&self, name: &str) -> Option<&QcDefinition> {
        self.fields_by_name
            .get(name)
            .map(|&index| &self.fields[index])
    }

    /// `initialGlobals` as words (`QcWords` over the value section).
    pub fn initial_globals_words(&self) -> Vec<u32> {
        self.initial_globals
            .chunks_exact(4)
            .map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
            .collect()
    }

    /// Machine functions (`QcMachine` constructor input).
    pub fn to_machine_functions(&self) -> Vec<QcFunction> {
        self.functions.iter().map(machine_function).collect()
    }

    /// Machine fields (`QcMachine.set_fields` input).
    pub fn to_machine_fields(&self) -> Vec<QcField> {
        self.fields
            .iter()
            .map(|definition| QcField {
                name: definition.name.clone(),
                offset: definition.offset,
                type_word: definition.value_type.as_str().to_string(),
            })
            .collect()
    }
}

/// Convert a program function to the machine's builtin-marked shape.
pub fn machine_function(function: &QcProgramFunction) -> QcFunction {
    let builtin = if function.first_statement < 0 {
        Some(crate::qc_machine::QcBuiltinFn::Numbered(
            -function.first_statement,
        ))
    } else if function.named_builtin {
        Some(crate::qc_machine::QcBuiltinFn::Named)
    } else {
        None
    };
    QcFunction {
        index: function.index,
        name: function.name.clone(),
        first_statement: function.first_statement.max(0) as usize,
        local_words: function.local_words,
        parameter_start: function.parameter_start,
        parameter_sizes: function.parameter_sizes.clone(),
        builtin,
    }
}

fn qc_byte_string_err(
    bytes: &[u8],
    offset: i32,
    source: &str,
) -> Result<String, QcProgramError> {
    if offset < 0 || offset as usize >= bytes.len() {
        return Err(QcProgramError::new(
            format!("invalid string offset {offset}"),
            source,
        ));
    }
    let offset = offset as usize;
    let mut text = String::new();
    for cursor in offset..bytes.len() {
        let byte = bytes[cursor];
        if byte == 0 {
            return Ok(text);
        }
        text.push(byte as char);
    }
    Err(QcProgramError::new(
        format!("unterminated string at {offset}"),
        source,
    ))
}

/// Bounds-checked little-endian cursor (`BinaryReader` in
/// `core/binary/index.ts`).
struct Reader<'a> {
    bytes: &'a [u8],
    cursor: usize,
    source: String,
}

impl Reader<'_> {
    fn i32(&mut self) -> i32 {
        let start = self.cursor;
        self.take(4);
        i32::from_le_bytes([
            self.bytes[start],
            self.bytes[start + 1],
            self.bytes[start + 2],
            self.bytes[start + 3],
        ])
    }

    fn u16(&mut self) -> u16 {
        let start = self.cursor;
        self.take(2);
        u16::from_le_bytes([self.bytes[start], self.bytes[start + 1]])
    }

    fn remaining(&self) -> usize {
        self.bytes.len() - self.cursor
    }

    fn take(&mut self, length: usize) {
        let offset = self.cursor;
        if offset + length > self.bytes.len() {
            self.cursor = self.bytes.len();
            panic!("BinaryReader range of {length} bytes exceeds {}-byte input at {offset}", self.bytes.len());
        }
        self.cursor += length;
    }

    fn read_bytes(&mut self, length: usize) -> Vec<u8> {
        let start = self.cursor;
        self.take(length);
        self.bytes[start..start + length].to_vec()
    }
}

fn section<'a>(
    all: &'a [u8],
    reader: &mut Reader<'_>,
    stride: usize,
    source: &str,
) -> Result<Reader<'a>, QcProgramError> {
    let offset = reader.i32();
    let count = reader.i32();
    if count < 0 {
        return Err(QcProgramError::new("negative section count", source));
    }
    if offset < 0 {
        return Err(QcProgramError::new(
            format!("range of {} bytes exceeds {}-byte input", count as usize * stride, all.len()),
            source,
        ));
    }
    let offset = offset as usize;
    let length = count as usize * stride;
    if offset + length > all.len() {
        return Err(QcProgramError::new(
            format!("range of {length} bytes exceeds {}-byte input", all.len()),
            source,
        ));
    }
    Ok(Reader {
        bytes: &all[offset..offset + length],
        cursor: 0,
        source: source.to_string(),
    })
}

/// `loadQcProgram` in `program.ts`.
pub fn load_qc_program(
    bytes: &[u8],
    expected_api: Option<&QuakeCApiIdentity>,
    source: &str,
) -> Result<QcProgram, QcProgramError> {
    let mut reader = Reader {
        bytes,
        cursor: 0,
        source: source.to_string(),
    };
    // Header reads must fail as a QcProgramError, not a panic: check
    // bounds up front so the cursor helpers never panic on them.
    if bytes.len() < 8 {
        return Err(QcProgramError::new(
            format!("range of 8 bytes exceeds {}-byte input", bytes.len()),
            source,
        ));
    }
    let version = reader.i32();
    let crc = reader.i32();
    if version != 6 {
        return Err(QcProgramError::new(
            format!("unsupported program version {version}"),
            source,
        ));
    }
    let api = if crc == 5927 {
        QuakeCApiIdentity {
            kind: "q1-netquake",
            program_version: 6,
            system_crc: 5927,
        }
    } else if crc == 54730 {
        QuakeCApiIdentity {
            kind: "q1-quakeworld",
            program_version: 6,
            system_crc: 54730,
        }
    } else {
        return Err(QcProgramError::new(
            format!("unknown system layout CRC {crc}"),
            source,
        ));
    };
    if let Some(expected) = expected_api {
        if expected.kind != api.kind {
            return Err(QcProgramError::new(
                format!("expected {}, found {}", expected.kind, api.kind),
                source,
            ));
        }
    }
    if bytes.len() < 60 {
        return Err(QcProgramError::new(
            format!("range of 60 bytes exceeds {}-byte input", bytes.len()),
            source,
        ));
    }
    let mut statements_reader = section(bytes, &mut reader, 8, source)?;
    let mut globals_reader = section(bytes, &mut reader, 8, source)?;
    let mut fields_reader = section(bytes, &mut reader, 8, source)?;
    let mut functions_reader = section(bytes, &mut reader, 36, source)?;
    let mut strings_reader = section(bytes, &mut reader, 1, source)?;
    let mut values_reader = section(bytes, &mut reader, 4, source)?;
    let entity_field_words = reader.i32();
    if entity_field_words <= 0 || entity_field_words > 65536 {
        return Err(QcProgramError::new(
            format!("invalid entity field count {entity_field_words}"),
            source,
        ));
    }
    let entity_field_words = entity_field_words as usize;
    let strings_len = strings_reader.bytes.len();
    let strings = strings_reader.read_bytes(strings_len);
    if strings.first() != Some(&0) {
        return Err(QcProgramError::new("string zero must be empty", source));
    }
    let values_len = values_reader.bytes.len();
    let initial_globals = values_reader.read_bytes(values_len);
    if initial_globals.len() < 28 * 4 {
        return Err(QcProgramError::new("missing reserved global words", source));
    }
    fn definitions(
        input: &mut Reader<'_>,
        field: bool,
        strings: &[u8],
        entity_field_words: usize,
        initial_len_words: usize,
        source: &str,
    ) -> Result<Vec<QcDefinition>, QcProgramError> {
        let mut result = Vec::new();
        while input.remaining() > 0 {
            let raw_type = input.u16();
            let offset = input.u16() as usize;
            let name = qc_byte_string_err(strings, input.i32(), source)?;
            let value_type = QcValueType::from_index((raw_type & 0x7fff) as usize);
            if field && (raw_type & 0x8000) != 0 {
                return Err(QcProgramError::new(
                    format!("invalid definition {name}"),
                    source,
                ));
            }
            let words = if value_type == QcValueType::Vector { 3 } else { 1 };
            let limit = if field {
                entity_field_words
            } else {
                initial_len_words
            };
            if offset + words > limit {
                return Err(QcProgramError::new(
                    format!("definition {name} exceeds its memory"),
                    source,
                ));
            }
            result.push(QcDefinition {
                value_type,
                native_type: raw_type & 0x7fff,
                save: (raw_type & 0x8000) != 0,
                offset,
                name,
            });
        }
        Ok(result)
    }
    let globals = definitions(
        &mut globals_reader,
        false,
        &strings,
        entity_field_words,
        initial_globals.len() / 4,
        source,
    )?;
    let fields = definitions(
        &mut fields_reader,
        true,
        &strings,
        entity_field_words,
        initial_globals.len() / 4,
        source,
    )?;
    let mut statements = Vec::new();
    while statements_reader.remaining() > 0 {
        let opcode = statements_reader.u16();
        let opcode = QcOpcode::from_u16(opcode).ok_or_else(|| {
            QcProgramError::new(format!("unsupported opcode {opcode}"), source)
        })?;
        statements.push(QcStatement {
            opcode,
            a: statements_reader.u16() as usize,
            b: statements_reader.u16() as usize,
            c: statements_reader.u16() as usize,
        });
    }
    let mut functions = Vec::new();
    while functions_reader.remaining() > 0 {
        let first_statement = functions_reader.i32();
        let parameter_start = functions_reader.i32();
        let local_words = functions_reader.i32();
        let _profile = functions_reader.i32();
        let name = qc_byte_string_err(&strings, functions_reader.i32(), source)?;
        let file = qc_byte_string_err(&strings, functions_reader.i32(), source)?;
        let count = functions_reader.i32();
        let sizes = functions_reader.read_bytes(8);
        if count < 0
            || count > 8
            || local_words < 0
            || parameter_start < 0
            || parameter_start as i64 + local_words as i64 > initial_globals.len() as i64 / 4
        {
            return Err(QcProgramError::new(
                format!("invalid function locals/parameters for {name}"),
                source,
            ));
        }
        let mut parameter_sizes = Vec::new();
        for size in &sizes[..count as usize] {
            if first_statement > 0 && *size != 1 && *size != 3 {
                return Err(QcProgramError::new(
                    format!("invalid parameter size for {name}"),
                    source,
                ));
            }
            parameter_sizes.push(*size as usize);
        }
        let parameter_total: i64 = parameter_sizes.iter().map(|size| *size as i64).sum();
        if first_statement as i64 >= statements.len() as i64
            || (first_statement > 0
                && parameter_start as i64 + parameter_total > initial_globals.len() as i64 / 4)
        {
            return Err(QcProgramError::new(
                format!("invalid entry point for {name}"),
                source,
            ));
        }
        let index = functions.len();
        functions.push(QcProgramFunction {
            index,
            first_statement,
            parameter_start: parameter_start as usize,
            local_words: local_words as usize,
            name: name.clone(),
            file,
            parameter_sizes,
            named_builtin: index > 0
                && first_statement == 0
                && parameter_start == 0
                && local_words == 0,
        });
    }
    if functions.is_empty() || statements.is_empty() {
        return Err(QcProgramError::new("empty function/statement table", source));
    }
    let mut globals_by_name = std::collections::HashMap::new();
    for (index, definition) in globals.iter().enumerate() {
        globals_by_name
            .entry(definition.name.clone())
            .or_insert(index);
    }
    let mut fields_by_name = std::collections::HashMap::new();
    for (index, definition) in fields.iter().enumerate() {
        fields_by_name
            .entry(definition.name.clone())
            .or_insert(index);
    }
    let mut functions_by_name = std::collections::HashMap::new();
    for function in &functions {
        functions_by_name
            .entry(function.name.clone())
            .or_insert(function.index);
    }
    let mut sorted_starts: Vec<usize> = functions
        .iter()
        .map(|function| function.first_statement.max(0) as usize)
        .collect();
    sorted_starts.sort_unstable();
    sorted_starts.dedup();
    // Digest is computed from the whole image (`createContentDigest`
    // over the SHA-256 hex of the bytes).
    let digest = quake_contracts::content::create_content_digest(&quake_foundation::sha256_hex(
        bytes,
    ));
    Ok(QcProgram {
        source: source.to_string(),
        api,
        statements,
        globals,
        fields,
        functions,
        strings,
        initial_globals,
        entity_field_words,
        checksum: qc_crc16(bytes),
        digest,
        globals_by_name,
        fields_by_name,
        functions_by_name,
        sorted_starts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc16_known_vectors() {
        // CRC-16/CCITT-FALSE check value for "123456789"
        assert_eq!(qc_crc16(b"123456789"), 0x29b1);
        assert_eq!(qc_crc16(b""), 0xffff);
    }

    #[test]
    fn byte_strings_read_to_nul() {
        let bytes: &[u8] = b"hello\0world\0";
        assert_eq!(qc_byte_string(bytes, 0).unwrap(), "hello");
        assert_eq!(qc_byte_string(bytes, 6).unwrap(), "world");
        assert_eq!(qc_byte_string(bytes, 12).unwrap_err(), "invalid string offset 12");
        assert_eq!(qc_byte_string(b"abc", 0).unwrap_err(), "unterminated string at 0");
    }

    #[test]
    fn signed_branch_sign_extends() {
        assert_eq!(signed_qc_branch(0x7fff), 0x7fff);
        assert_eq!(signed_qc_branch(0x8000), -0x8000);
        assert_eq!(signed_qc_branch(0xffff), -1);
        assert_eq!(signed_qc_branch(0), 0);
    }

    #[test]
    fn function_end_locates_next_start() {
        let starts = vec![0, 10, 25, 40];
        assert_eq!(qc_function_end(0, &starts, 50), 10);
        assert_eq!(qc_function_end(10, &starts, 50), 25);
        assert_eq!(qc_function_end(40, &starts, 50), 50);
        assert_eq!(qc_function_end(0, &[], 7), 7);
    }

    fn push_i32(out: &mut Vec<u8>, value: i32) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn push_u16(out: &mut Vec<u8>, value: u16) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn string_table(names: &[&str]) -> (Vec<u8>, std::collections::HashMap<String, i32>) {
        let mut bytes = vec![0u8];
        let mut offsets = std::collections::HashMap::new();
        for name in names {
            offsets.insert(name.to_string(), bytes.len() as i32);
            bytes.extend_from_slice(name.as_bytes());
            bytes.push(0);
        }
        (bytes, offsets)
    }

    fn program_image(
        crc: i32,
        entity_field_words: i32,
        strings: &[u8],
        statements: &[(u16, u16, u16, u16)],
        globals: &[(u16, u16, i32)],
        fields: &[(u16, u16, i32)],
        functions: &[(i32, i32, i32, i32, i32, i32, i32, [u8; 8])],
        values: &[u8],
    ) -> Vec<u8> {
        let mut statements_bytes = Vec::new();
        for (opcode, a, b, c) in statements {
            push_u16(&mut statements_bytes, *opcode);
            push_u16(&mut statements_bytes, *a);
            push_u16(&mut statements_bytes, *b);
            push_u16(&mut statements_bytes, *c);
        }
        let mut globals_bytes = Vec::new();
        for (raw_type, offset, name) in globals {
            push_u16(&mut globals_bytes, *raw_type);
            push_u16(&mut globals_bytes, *offset);
            push_i32(&mut globals_bytes, *name);
        }
        let mut fields_bytes = Vec::new();
        for (raw_type, offset, name) in fields {
            push_u16(&mut fields_bytes, *raw_type);
            push_u16(&mut fields_bytes, *offset);
            push_i32(&mut fields_bytes, *name);
        }
        let mut functions_bytes = Vec::new();
        for function in functions {
            push_i32(&mut functions_bytes, function.0);
            push_i32(&mut functions_bytes, function.1);
            push_i32(&mut functions_bytes, function.2);
            push_i32(&mut functions_bytes, function.3);
            push_i32(&mut functions_bytes, function.4);
            push_i32(&mut functions_bytes, function.5);
            push_i32(&mut functions_bytes, function.6);
            functions_bytes.extend_from_slice(&function.7);
        }
        let mut out = Vec::new();
        push_i32(&mut out, 6);
        push_i32(&mut out, crc);
        let mut offset = 60i32;
        let sections: Vec<(i32, i32)> = [
            (offset, statements.len() as i32),
            (offset + statements_bytes.len() as i32, globals.len() as i32),
            (
                offset + statements_bytes.len() as i32 + globals_bytes.len() as i32,
                fields.len() as i32,
            ),
            (
                offset
                    + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32,
                functions.len() as i32,
            ),
            (
                offset
                    + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32
                    + functions_bytes.len() as i32,
                strings.len() as i32,
            ),
            (
                offset
                    + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32
                    + functions_bytes.len() as i32
                    + strings.len() as i32,
                (values.len() / 4) as i32,
            ),
        ];
        for (section_offset, count) in sections {
            push_i32(&mut out, section_offset);
            push_i32(&mut out, count);
        }
        push_i32(&mut out, entity_field_words);
        out.extend_from_slice(&statements_bytes);
        out.extend_from_slice(&globals_bytes);
        out.extend_from_slice(&fields_bytes);
        out.extend_from_slice(&functions_bytes);
        out.extend_from_slice(strings);
        out.extend_from_slice(values);
        out
    }

    fn synthetic_program(crc: i32) -> Vec<u8> {
        let (strings, offsets) = string_table(&[
            "ga", "gv", "gs", "op", "health", "origin", "builtins0", "main", "test.qc",
            "ex_centerprint",
        ]);
        let mut values = vec![0u8; 64 * 4];
        values[10 * 4..10 * 4 + 4].copy_from_slice(&2.0f32.to_le_bytes());
        values[11 * 4..11 * 4 + 4].copy_from_slice(&3.0f32.to_le_bytes());
        program_image(
            crc,
            16,
            &strings,
            &[(6, 10, 11, 1), (43, 1, 0, 0)],
            &[
                (2, 10, offsets["ga"]),
                (3, 20, offsets["gv"]),
                (0x8002, 30, offsets["gs"]),
                (99, 40, offsets["op"]),
            ],
            &[
                (2, 0, offsets["health"]),
                (3, 1, offsets["origin"]),
            ],
            &[
                (-1, 0, 0, 0, offsets["builtins0"], offsets["test.qc"], 0, [0; 8]),
                (0, 32, 1, 0, offsets["main"], offsets["test.qc"], 1, [1, 0, 0, 0, 0, 0, 0, 0]),
                (0, 0, 0, 0, offsets["ex_centerprint"], offsets["test.qc"], 0, [0; 8]),
            ],
            &values,
        )
    }

    #[test]
    fn parses_synthetic_program() {
        let image = synthetic_program(5927);
        let program = load_qc_program(&image, None, "progs.dat").unwrap();
        assert_eq!(program.api.kind, "q1-netquake");
        assert_eq!(program.api.system_crc, 5927);
        assert_eq!(program.entity_field_words, 16);
        assert_eq!(program.statements.len(), 2);
        assert_eq!(program.statements[0].opcode, QcOpcode::AddF);
        assert_eq!(program.globals.len(), 4);
        assert_eq!(program.globals[1].value_type, QcValueType::Vector);
        assert!(program.globals[2].save);
        assert_eq!(program.globals[3].value_type, QcValueType::Opaque);
        assert_eq!(program.fields[1].offset, 1);
        assert_eq!(program.functions.len(), 3);
        assert!(!program.functions[0].named_builtin);
        assert!(program.functions[2].named_builtin);
        assert_eq!(program.functions[1].parameter_sizes, vec![1]);
        assert_eq!(program.function_named("main").unwrap().index, 1);
        assert_eq!(program.function_end(0), image_len_placeholder(&program));
        assert!(program.digest.starts_with("sha256:"));
        assert_eq!(program.digest.len(), 71);
        let qw = load_qc_program(&synthetic_program(54730), None, "progs.dat").unwrap();
        assert_eq!(qw.api.kind, "q1-quakeworld");
        let expected = QuakeCApiIdentity {
            kind: "q1-quakeworld",
            program_version: 6,
            system_crc: 54730,
        };
        assert!(load_qc_program(&image, Some(&expected), "progs.dat").is_err());
    }

    fn image_len_placeholder(program: &QcProgram) -> usize {
        program.statements.len()
    }

    #[test]
    fn parsed_program_executes_through_globals() {
        use crate::qc_machine::QcMachine;
        let image = synthetic_program(5927);
        let program = load_qc_program(&image, None, "progs.dat").unwrap();
        let mut machine = QcMachine::new(
            program.initial_globals_words(),
            program.to_machine_functions(),
            program.statements.clone(),
        );
        machine.set_fields(program.to_machine_fields());
        for definition in &program.globals {
            machine.set_global_offset(definition.name.clone(), definition.offset);
        }
        assert_eq!(machine.global_offset("ga").unwrap(), 10);
        machine.execute(1, 1).unwrap();
        assert_eq!(machine.get_float(1), 5.0);
    }

    #[test]
    fn rejects_invalid_programs() {
        let image = synthetic_program(5927);
        let mut bad_version = image.clone();
        bad_version[0..4].copy_from_slice(&5i32.to_le_bytes());
        assert!(load_qc_program(&bad_version, None, "progs.dat")
            .unwrap_err()
            .message
            .contains("unsupported program version"));
        let mut bad_crc = image.clone();
        bad_crc[4..8].copy_from_slice(&123i32.to_le_bytes());
        assert!(load_qc_program(&bad_crc, None, "progs.dat")
            .unwrap_err()
            .message
            .contains("unknown system layout CRC"));
        let program = load_qc_program(&image, None, "progs.dat").unwrap();
        assert_eq!(
            program.function_at(0).unwrap_err().message,
            "invalid function 0"
        );
        assert_eq!(
            program.function_named("missing").unwrap_err().message,
            "missing function missing"
        );
    }
}
