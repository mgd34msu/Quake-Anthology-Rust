// SPDX-License-Identifier: GPL-2.0-or-later
//! Structure field reader translated from id Software's
//! `code/botlib/l_struct.c` and `l_struct.h`.
//! Port of `bots/behavior/library/structure.ts`.

use std::rc::Rc;

use crate::legacy_script::lexer::{ScriptDiagnostic, ScriptLanguageError, NUMBER_FLOAT};
use crate::legacy_script::preprocessor::debug_float_value;
use crate::legacy_script::token_memory::{ScriptToken, ScriptTokenRecord};

const SOURCE_INT_MIN: i32 = -32_768;
const SOURCE_INT_MAX: i32 = 32_767;
const DEFAULT_STRING_BYTES: usize = 79;

pub const MAX_STRINGFIELD: usize = 80;

pub mod field_type {
    pub const CHAR: i32 = 1;
    pub const INT: i32 = 2;
    pub const FLOAT: i32 = 3;
    pub const STRING: i32 = 4;
    pub const STRUCT: i32 = 6;
    pub const TYPE: i32 = 0xff;
    pub const ARRAY: i32 = 0x100;
    pub const BOUNDED: i32 = 0x200;
    pub const UNSIGNED: i32 = 0x400;
}

#[derive(Clone, Debug)]
pub struct StructureFieldDefinition {
    pub name: String,
    pub offset: usize,
    pub field_type: i32,
    pub maxarray: usize,
    pub floatmin: f64,
    pub floatmax: f64,
    pub substruct: Option<Rc<StructureDefinition>>,
}

#[derive(Clone, Debug)]
pub struct StructureDefinition {
    pub size: usize,
    pub fields: Vec<StructureFieldDefinition>,
}

pub type StructureWrite = dyn FnMut(&str) -> i32 + 'static;

pub fn find_structure_field<'a>(
    fields: &'a [StructureFieldDefinition],
    name: &str,
) -> Option<&'a StructureFieldDefinition> {
    let wanted = c_string(name);
    fields.iter().find(|field| c_string(&field.name) == wanted)
}

fn c_string(value: &str) -> String {
    match value.find('\0') {
        Some(index) => value[..index].to_string(),
        None => value.to_string(),
    }
}

fn f(value: f64) -> f64 {
    value as f32 as f64
}

fn structure_float(value: f64) -> f64 {
    let result = f(value);
    if value.is_finite() && !result.is_finite() {
        panic!("structure value exceeds the source float conversion range");
    }
    result
}

pub trait StructureTokenSource {
    fn next(&mut self) -> Option<ScriptTokenRecord>;
    fn unread(&mut self, record: &ScriptTokenRecord);
}

#[derive(Clone, Debug)]
pub struct StructureField {
    pub name: String,
    pub location: StructureLocation,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StructureLocation {
    pub path: String,
    pub line: i32,
    pub column: i32,
}

/// Recorded `fail()` outcome; `read_structure` maps it to `false`.
type Recorded = Result<(), ()>;

fn positive_integer(value: usize, label: &str) {
    if value < 1 {
        panic!("{label} must be a positive integer");
    }
}

fn byte_string(value: &str, maximum_bytes: usize) -> String {
    let text = c_string(value);
    let text: String = text.chars().take(maximum_bytes).collect();
    for character in text.chars() {
        if character as u32 > 255 {
            panic!("structure strings require source bytes");
        }
    }
    text
}

const PUNCT_SUBTRACT: i32 = 30;
const PUNCT_COMMA: i32 = 40;
#[allow(dead_code)]
const PUNCT_BRACE_OPEN: i32 = 46;
const PUNCT_BRACE_CLOSE: i32 = 47;

fn is_punctuation(record: &ScriptTokenRecord, punctuation: i32) -> bool {
    matches!(&record.token, ScriptToken::Punctuation { punctuation: value, .. } if *value == punctuation)
}

fn token_text(record: &ScriptTokenRecord) -> String {
    match &record.token {
        ScriptToken::Primitive { text, .. } => text.clone(),
        ScriptToken::String { text, .. } => text.clone(),
        ScriptToken::Literal { text, .. } => text.clone(),
        ScriptToken::Number { text, .. } => text.clone(),
        ScriptToken::Name { text, .. } => text.clone(),
        ScriptToken::Punctuation { text, .. } => text.clone(),
    }
}

fn field_view(offset: usize, size: usize, bytes: &[u8]) {
    if offset + size > bytes.len() {
        panic!("structure field exceeds its source allocation");
    }
}

fn location_of(record: &ScriptTokenRecord) -> StructureLocation {
    StructureLocation {
        path: record.location_path.clone(),
        line: record.location_line,
        column: record.location_column,
    }
}

pub struct StructureReader<'a> {
    source: &'a mut dyn StructureTokenSource,
    path: String,
    reported: Vec<ScriptDiagnostic>,
}

impl<'a> StructureReader<'a> {
    pub fn new(
        source: &'a mut dyn StructureTokenSource,
        path: String,
        prior_diagnostics: &[ScriptDiagnostic],
    ) -> StructureReader<'a> {
        if path.is_empty() {
            panic!("structure source path cannot be empty");
        }
        StructureReader {
            source,
            path,
            reported: prior_diagnostics.to_vec(),
        }
    }

    pub fn diagnostics(&self) -> Vec<ScriptDiagnostic> {
        self.reported.clone()
    }

    pub fn begin(&mut self) {
        self.expect_text("{");
    }

    pub fn next_field(&mut self) -> Option<StructureField> {
        let record = self.expect_any("expected structure field or closing brace");
        if is_punctuation(&record, PUNCT_BRACE_CLOSE) {
            return None;
        }
        Some(StructureField {
            name: token_text(&record),
            location: location_of(&record),
        })
    }

    pub fn reject_field(&mut self, field: &StructureField) -> ScriptLanguageError {
        self.fail_record(
            &format!("unknown structure field {}", field.name),
            field.location.clone(),
        );
        ScriptLanguageError {
            diagnostic: self.reported.last().unwrap().clone(),
            diagnostics: self.reported.clone(),
        }
    }

    pub fn read_int(&mut self) -> i32 {
        let (value, location) = self.read_number(false);
        if value.fract() != 0.0 || value < SOURCE_INT_MIN as f64 || value > SOURCE_INT_MAX as f64 {
            self.fail_record(
                &format!(
                    "value {value} out of range [{}, {}]",
                    SOURCE_INT_MIN, SOURCE_INT_MAX
                ),
                location,
            );
            panic!("structure readInt range check");
        }
        value as i32
    }

    pub fn read_float(&mut self) -> f64 {
        let (value, _) = self.read_number(true);
        structure_float(value)
    }

    pub fn read_string(&mut self, maximum_bytes: usize) -> String {
        match self.read_string_rec(maximum_bytes) {
            Ok(value) => value,
            Err(()) => panic!("structure readString"),
        }
    }

    fn read_string_rec(&mut self, maximum_bytes: usize) -> Result<String, ()> {
        positive_integer(maximum_bytes, "maximum string bytes");
        let record = self.expect_any_rec("expected string")?;
        match &record.token {
            ScriptToken::String { value, .. } | ScriptToken::Literal { value, .. } => {
                let value = value.clone();
                Ok(byte_string(&value, maximum_bytes))
            }
            _ => {
                self.fail_record(
                    &format!("expected string, found {}", token_text(&record)),
                    location_of(&record),
                );
                Err(())
            }
        }
    }

    /// ReadStructure writes the caller's allocation, including
    /// successful prefixes on failure.
    pub fn read_structure(
        &mut self,
        definition: &StructureDefinition,
        bytes: &mut [u8],
        base: usize,
    ) -> bool {
        matches!(self.read_structure_inner(definition, bytes, base), Ok(()))
    }

    fn read_structure_inner(
        &mut self,
        definition: &StructureDefinition,
        bytes: &mut [u8],
        base: usize,
    ) -> Recorded {
        self.expect_text_rec("{")?;
        loop {
            let record = self.expect_any_rec("couldn't read expected token")?;
            if token_text(&record) == "}" {
                return Ok(());
            }
            let Some(field) =
                find_structure_field(&definition.fields, &token_text(&record)).cloned()
            else {
                self.fail_record(
                    &format!("unknown structure field {}", token_text(&record)),
                    location_of(&record),
                );
                return Err(());
            };
            let array = field.field_type & field_type::ARRAY != 0;
            if array {
                self.expect_text_rec("{")?;
            }
            let mut offset = base + field.offset;
            let mut remaining = if array { field.maxarray } else { 1 };
            while remaining > 0 {
                remaining -= 1;
                if array && self.check_text("}") {
                    break;
                }
                match field.field_type & field_type::TYPE {
                    field_type::CHAR => {
                        self.read_char_field(&field, bytes, offset)?;
                        offset += 1;
                    }
                    field_type::INT | field_type::FLOAT => {
                        self.read_number_field(&field, bytes, offset)?;
                        offset += 4;
                    }
                    field_type::STRING => {
                        let value = self.read_string_rec(DEFAULT_STRING_BYTES)?;
                        field_view(offset, MAX_STRINGFIELD, bytes);
                        let target = &mut bytes[offset..offset + MAX_STRINGFIELD];
                        for (index, slot) in target.iter_mut().enumerate() {
                            *slot = value
                                .chars()
                                .nth(index)
                                .map(|character| character as u8)
                                .unwrap_or(0);
                        }
                        offset += MAX_STRINGFIELD;
                    }
                    field_type::STRUCT => {
                        let Some(substruct) = field.substruct.clone() else {
                            self.fail_record("BUG: no sub structure defined", location_of(&record));
                            return Err(());
                        };
                        let size = substruct.size;
                        let _ = self.read_structure(&substruct, bytes, offset);
                        offset += size;
                    }
                    _ => {}
                }
                if array {
                    let separator = self.expect_any_rec("couldn't read expected token")?;
                    if token_text(&separator) == "}" {
                        break;
                    }
                    if token_text(&separator) != "," {
                        self.fail_record(
                            &format!("expected a comma, found {}", token_text(&separator)),
                            location_of(&separator),
                        );
                        return Err(());
                    }
                }
            }
        }
    }

    fn check_text(&mut self, text: &str) -> bool {
        let Some(record) = self.source.next() else {
            return false;
        };
        if token_text(&record) == text {
            return true;
        }
        self.source.unread(&record);
        false
    }

    fn read_char_field(
        &mut self,
        field: &StructureFieldDefinition,
        bytes: &mut [u8],
        offset: usize,
    ) -> Recorded {
        let record = self.expect_any_rec("couldn't read expected token")?;
        if matches!(&record.token, ScriptToken::Literal { .. }) {
            let value = match &record.token {
                ScriptToken::Literal { value, .. } => value.clone(),
                _ => unreachable!(),
            };
            let text = byte_string(&value, 1);
            field_view(offset, 1, bytes);
            bytes[offset] = if text.is_empty() {
                0
            } else {
                text.chars().next().unwrap() as u8
            };
            return Ok(());
        }
        self.source.unread(&record);
        self.read_number_field(field, bytes, offset)
    }

    fn read_number_field(
        &mut self,
        field: &StructureFieldDefinition,
        bytes: &mut [u8],
        offset: usize,
    ) -> Recorded {
        let mut record = self.expect_any_rec("couldn't read expected token")?;
        let unsigned = field.field_type & field_type::UNSIGNED != 0;
        let bounded = field.field_type & field_type::BOUNDED != 0;
        let raw_type = field.field_type & field_type::TYPE;
        let mut negative = false;
        if matches!(&record.token, ScriptToken::Punctuation { .. }) {
            if unsigned {
                self.fail_record(
                    &format!("expected unsigned value, found {}", token_text(&record)),
                    location_of(&record),
                );
                return Err(());
            }
            if !is_punctuation(&record, PUNCT_SUBTRACT) {
                self.fail_record(
                    &format!("unexpected punctuation {}", token_text(&record)),
                    location_of(&record),
                );
                return Err(());
            }
            negative = true;
            record = self.expect_any_rec("couldn't read expected token")?;
        }
        if !matches!(&record.token, ScriptToken::Number { .. }) {
            self.fail_record(
                &format!("expected number, found {}", token_text(&record)),
                location_of(&record),
            );
            return Err(());
        }
        let (flags, integer_value, float_value) = number_parts(&record);
        let float = flags & NUMBER_FLOAT != 0;
        if float && raw_type != field_type::FLOAT {
            self.fail_record("unexpected float", location_of(&record));
            return Err(());
        }
        if !float && negative && integer_value == i32::MIN {
            panic!("structure negation exceeds the source signed-long range");
        }
        let raw = if float {
            float_value
        } else {
            integer_value as f64
        };
        let value = if negative { -raw } else { raw };
        let minimum = f(field.floatmin);
        let maximum = f(field.floatmax);
        if raw_type == field_type::CHAR || raw_type == field_type::INT {
            let mut low: f64 = if unsigned {
                0.0
            } else if raw_type == field_type::CHAR {
                -128.0
            } else {
                -32768.0
            };
            let mut high: f64 = if raw_type == field_type::CHAR {
                if unsigned {
                    255.0
                } else {
                    127.0
                }
            } else if unsigned {
                65535.0
            } else {
                32767.0
            };
            if bounded {
                low = low.max(minimum).trunc();
                high = high.min(maximum).trunc();
            }
            if value < low || value > high {
                self.fail_record(
                    &format!("value {value} out of range [{low}, {high}]"),
                    location_of(&record),
                );
                return Err(());
            }
        } else if bounded && (value < minimum || value > maximum) {
            let bounds = format!(
                "[{}, {}]",
                structure_decimal(minimum),
                structure_decimal(maximum)
            );
            if float {
                self.fail_record(
                    &format!("float out of range {bounds}"),
                    location_of(&record),
                );
            } else {
                self.fail_record(
                    &format!("value {value} out of range {bounds}"),
                    location_of(&record),
                );
            }
            return Err(());
        }
        let size = if raw_type == field_type::CHAR { 1 } else { 4 };
        field_view(offset, size, bytes);
        match raw_type {
            // DataView setUint8 wraps modulo 256; a direct float cast
            // would saturate negatives to zero instead.
            field_type::CHAR => bytes[offset] = value as i32 as u8,
            field_type::INT => {
                bytes[offset..offset + 4].copy_from_slice(&(value as i32).to_le_bytes())
            }
            field_type::FLOAT => bytes[offset..offset + 4]
                .copy_from_slice(&(structure_float(value) as f32).to_le_bytes()),
            _ => {}
        }
        Ok(())
    }

    pub fn read_float_array(&mut self, maximum_values: usize) -> Vec<f64> {
        positive_integer(maximum_values, "maximum array values");
        self.expect_text("{");
        let mut values = Vec::new();
        while values.len() < maximum_values {
            let record = self.expect_any("expected array value or closing brace");
            if is_punctuation(&record, PUNCT_BRACE_CLOSE) {
                return values;
            }
            self.source.unread(&record);
            values.push(self.read_float());
            let separator = self.expect_any("expected comma or closing brace");
            if is_punctuation(&separator, PUNCT_BRACE_CLOSE) {
                return values;
            }
            if !is_punctuation(&separator, PUNCT_COMMA) {
                self.fail_record(
                    &format!("expected a comma, found {}", token_text(&separator)),
                    location_of(&separator),
                );
                panic!("structure float array separator");
            }
        }
        values
    }

    fn read_number(&mut self, float_field: bool) -> (f64, StructureLocation) {
        let mut record = self.expect_any("expected number");
        let mut negative = false;
        if matches!(&record.token, ScriptToken::Punctuation { .. }) {
            if !is_punctuation(&record, PUNCT_SUBTRACT) {
                self.fail_record(
                    &format!("unexpected punctuation {}", token_text(&record)),
                    location_of(&record),
                );
                panic!("structure readNumber punctuation");
            }
            negative = true;
            record = self.expect_any("expected number after minus sign");
        }
        if !matches!(&record.token, ScriptToken::Number { .. }) {
            self.fail_record(
                &format!("expected number, found {}", token_text(&record)),
                location_of(&record),
            );
            panic!("structure readNumber type");
        }
        let (flags, integer_value, float_value) = number_parts(&record);
        if !float_field && flags & NUMBER_FLOAT != 0 {
            self.fail_record("unexpected float", location_of(&record));
            panic!("structure readNumber float flag");
        }
        if flags & NUMBER_FLOAT == 0 && negative && integer_value == i32::MIN {
            panic!("structure negation exceeds the source signed-long range");
        }
        let value = if flags & NUMBER_FLOAT != 0 {
            float_value
        } else {
            integer_value as f64
        };
        let value = if negative { -value } else { value };
        (value, location_of(&record))
    }

    fn expect_text(&mut self, text: &str) {
        let record = self.expect_any(&format!("expected {text}"));
        if token_text(&record) != text {
            self.fail_record(
                &format!("expected {text}, found {}", token_text(&record)),
                location_of(&record),
            );
            panic!("structure expect text");
        }
    }

    fn expect_text_rec(&mut self, text: &str) -> Recorded {
        let record = self.expect_any_rec(&format!("expected {text}"))?;
        if token_text(&record) != text {
            self.fail_record(
                &format!("expected {text}, found {}", token_text(&record)),
                location_of(&record),
            );
            return Err(());
        }
        Ok(())
    }

    fn expect_any(&mut self, message: &str) -> ScriptTokenRecord {
        match self.source.next() {
            Some(token) => token,
            None => {
                self.fail_record(
                    message,
                    StructureLocation {
                        path: self.path.clone(),
                        line: 1,
                        column: 1,
                    },
                );
                panic!("structure expect token");
            }
        }
    }

    fn expect_any_rec(&mut self, message: &str) -> Result<ScriptTokenRecord, ()> {
        match self.source.next() {
            Some(token) => Ok(token),
            None => {
                self.fail_record(
                    message,
                    StructureLocation {
                        path: self.path.clone(),
                        line: 1,
                        column: 1,
                    },
                );
                Err(())
            }
        }
    }

    fn fail_record(&mut self, message: &str, location: StructureLocation) {
        self.reported.push(ScriptDiagnostic {
            severity: "error".to_string(),
            message: message.to_string(),
            path: location.path.clone(),
            line: location.line,
            column: location.column,
        });
    }
}

fn number_parts(record: &ScriptTokenRecord) -> (i32, i32, f64) {
    match &record.token {
        ScriptToken::Number {
            flags,
            integer_value,
            float_value,
            ..
        } => (*flags, *integer_value as i32, *float_value),
        _ => (0, 0, 0.0),
    }
}

/// sprintf `%f` on a promoted binary32, with the source's
/// default (nearest-even) rounding mode.
pub fn structure_decimal(value: f64) -> String {
    if value.is_nan() {
        return if value.is_sign_negative() {
            "-nan".to_string()
        } else {
            "nan".to_string()
        };
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            "-inf".to_string()
        } else {
            "inf".to_string()
        };
    }
    debug_float_value(f(value))
}

pub fn write_indent<'w>(emit: &mut (dyn FnMut(&str) -> i32 + 'w), indent: usize) -> bool {
    let mut remaining = indent;
    while remaining > 0 {
        remaining -= 1;
        if emit("\t") < 0 {
            return false;
        }
    }
    true
}

pub fn write_float<'w>(emit: &mut (dyn FnMut(&str) -> i32 + 'w), value: f64) -> bool {
    let mut text = structure_decimal(value);
    while text.len() > 1 {
        let character = text.as_bytes()[text.len() - 1] as char;
        if character != '0' && character != '.' {
            break;
        }
        text.truncate(text.len() - 1);
        if character == '.' {
            break;
        }
    }
    emit(&text) >= 0
}

pub fn write_struct_with_indent<'w>(
    emit: &mut (dyn FnMut(&str) -> i32 + 'w),
    definition: &StructureDefinition,
    bytes: &[u8],
    indent: usize,
    base: usize,
) -> bool {
    if !write_indent(emit, indent) || emit("{\r\n") < 0 {
        return false;
    }
    let indent = indent + 1;
    for field in &definition.fields {
        if !write_indent(emit, indent) || emit(&format!("{}\t", c_string(&field.name))) < 0 {
            return false;
        }
        let mut offset = base + field.offset;
        let array = field.field_type & field_type::ARRAY != 0;
        if array && emit("{") < 0 {
            return false;
        }
        let mut remaining = if array { field.maxarray } else { 1 };
        while remaining > 0 {
            remaining -= 1;
            match field.field_type & field_type::TYPE {
                field_type::CHAR => {
                    field_view(offset, 1, bytes);
                    if emit(&format!("{}", bytes[offset] as i8)) < 0 {
                        return false;
                    }
                    offset += 1;
                }
                field_type::INT => {
                    field_view(offset, 4, bytes);
                    let value = i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
                    if emit(&value.to_string()) < 0 {
                        return false;
                    }
                    offset += 4;
                }
                field_type::FLOAT => {
                    field_view(offset, 4, bytes);
                    let value = f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
                    if !write_float(emit, value as f64) {
                        return false;
                    }
                    offset += 4;
                }
                field_type::STRING => {
                    let mut text = String::new();
                    let mut index = offset;
                    loop {
                        field_view(index, 1, bytes);
                        let byte = bytes[index];
                        if byte == 0 {
                            break;
                        }
                        text.push(byte as char);
                        index += 1;
                    }
                    if emit(&format!("\"{text}\"")) < 0 {
                        return false;
                    }
                    offset += MAX_STRINGFIELD;
                }
                field_type::STRUCT => {
                    let Some(substruct) = &field.substruct else {
                        panic!("WriteStructWithIndent: null source substructure");
                    };
                    if !write_struct_with_indent(emit, substruct, bytes, indent, base) {
                        return false;
                    }
                    offset += substruct.size;
                }
                _ => {}
            }
            if array && emit(if remaining > 0 { "," } else { "}" }) < 0 {
                return false;
            }
        }
        if emit("\r\n") < 0 {
            return false;
        }
    }
    write_indent(emit, indent - 1) && emit("}\r\n") >= 0
}

pub fn write_structure<'w>(
    emit: &mut (dyn FnMut(&str) -> i32 + 'w),
    definition: &StructureDefinition,
    bytes: &[u8],
) -> bool {
    write_struct_with_indent(emit, definition, bytes, 0, 0)
}
