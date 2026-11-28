// SPDX-License-Identifier: GPL-2.0-or-later
//! Native-primary compatibility readers.
//! Port of `src/compat/q2/native-primary-reader.ts`.

use crate::save_value::SaveReader;

/// `nativeOffset` in `compat/q2/native-primary-reader.ts`: a PE
/// address fitting the 32-bit guest address space.
pub fn native_offset(reader: &SaveReader<'_>) -> Result<u32, crate::save_value::SaveFormatError> {
    let value = reader.integer(0)?;
    if value > 0xffff_ffff {
        return reader.fail("native offset exceeds PE address space");
    }
    Ok(value as u32)
}

/// `nativeRegion` in `compat/q2/native-primary-reader.ts`.
pub fn native_region(
    reader: &SaveReader<'_>,
) -> Result<(u32, u32), crate::save_value::SaveFormatError> {
    let entry = native_offset(&reader.field("entry")?)?;
    let join = native_offset(&reader.field("join")?)?;
    if entry == join {
        return reader.fail("source region must contain instructions");
    }
    Ok((entry, join))
}

/// `nativeScalar` in `compat/q2/native-primary-reader.ts`.
pub fn native_scalar(
    reader: &SaveReader<'_>,
) -> Result<String, crate::save_value::SaveFormatError> {
    reader.choice(&[
        "int8", "uint8", "int16", "uint16", "int32", "uint32", "int64", "uint64", "float32",
        "float64",
    ])
}

/// `nativeRegister` in `compat/q2/native-primary-reader.ts`.
pub fn native_register(
    reader: &SaveReader<'_>,
) -> Result<String, crate::save_value::SaveFormatError> {
    reader.choice(&[
        "rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12",
        "r13", "r14", "r15",
    ])
}

/// `NativeItemField` in `compat/q2/native-primary-reader.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeField {
    pub record: String,
    pub offset: u32,
    pub encoding: String,
}

/// `nativeField` in `compat/q2/native-primary-reader.ts`.
pub fn native_field(
    reader: &SaveReader<'_>,
) -> Result<NativeField, crate::save_value::SaveFormatError> {
    Ok(NativeField {
        record: reader
            .field("record")?
            .choice(&["entity", "client", "image"])?,
        offset: native_offset(&reader.field("offset")?)?,
        encoding: native_scalar(&reader.field("encoding")?)?,
    })
}

/// `NativeItemTest` in `compat/q2/native-primary-reader.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeTest {
    pub kind: String,
    pub field: NativeField,
    pub mask: Option<u32>,
    pub comparison: String,
    pub value: f64,
    pub rva: Option<u32>,
    pub indirections: Vec<u32>,
}

/// `nativeTest` in `compat/q2/native-primary-reader.ts`.
pub fn native_test(
    reader: &SaveReader<'_>,
) -> Result<NativeTest, crate::save_value::SaveFormatError> {
    if reader.field("kind")?.choice(&["scalar", "pointer"])? == "pointer" {
        let field = reader.field("field")?;
        let field = NativeField {
            record: field
                .field("record")?
                .choice(&["entity", "client", "image"])?,
            offset: native_offset(&field.field("offset")?)?,
            encoding: String::new(),
        };
        let (rva, indirections) = match reader.field("value")?.nullable(|value| {
            Ok::<(u32, Vec<u32>), crate::save_value::SaveFormatError>((
                native_offset(&value.field("rva")?)?,
                value
                    .field("indirections")?
                    .list(|entry| native_offset(&entry))?,
            ))
        })? {
            Some((rva, indirections)) => (Some(rva), indirections),
            None => (None, Vec::new()),
        };
        Ok(NativeTest {
            kind: "pointer".to_owned(),
            field,
            mask: None,
            comparison: String::new(),
            value: 0.0,
            rva,
            indirections,
        })
    } else {
        Ok(NativeTest {
            kind: "scalar".to_owned(),
            field: native_field(&reader.field("field")?)?,
            mask: reader
                .field("mask")?
                .nullable(|value| native_offset(&value))?,
            comparison: reader.field("comparison")?.choice(&["equals", "at-most"])?,
            value: reader.field("value")?.finite()?,
            rva: None,
            indirections: Vec::new(),
        })
    }
}

/// `NativeAbi` essentials in `compat/q2/native-primary-reader.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeAbi {
    pub kind: String,
    pub image: String,
    pub call: String,
    pub pointer_bytes: i64,
}

/// `nativeAbi` in `compat/q2/native-primary-reader.ts`.
pub fn native_abi(
    reader: &SaveReader<'_>,
    expected: &NativeAbi,
) -> Result<NativeAbi, crate::save_value::SaveFormatError> {
    reader.field("kind")?.literal_string(&expected.kind)?;
    reader.field("image")?.literal_string(&expected.image)?;
    reader.field("call")?.literal_string(&expected.call)?;
    reader
        .field("pointerBytes")?
        .literal_i64(expected.pointer_bytes)?;
    Ok(expected.clone())
}

/// `GuestCallSignature` essentials in `compat/q2/native-primary-reader.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestSignature {
    pub parameters: Vec<String>,
    pub result: String,
    pub variadic: bool,
}

/// `nativeSignature` in `compat/q2/native-primary-reader.ts`.
pub fn native_signature(
    reader: &SaveReader<'_>,
    abi: &NativeAbi,
) -> Result<GuestSignature, crate::save_value::SaveFormatError> {
    native_abi(&reader.field("abi")?, abi)?;
    let value = |reader: &SaveReader<'_>| -> Result<String, crate::save_value::SaveFormatError> {
        reader.field("kind")?.literal_string("scalar")?;
        if reader.field("storage")?.string()? == "pointer" {
            Ok("pointer".to_owned())
        } else {
            native_scalar(&reader.field("storage")?)
        }
    };
    let parameters = reader
        .field("parameters")?
        .list(|parameter| value(&parameter))?;
    let result = reader.field("result")?;
    let result = if result.string()? == "void" {
        "void".to_owned()
    } else {
        value(&result)?
    };
    reader.field("variadic")?.literal_bool(false)?;
    Ok(GuestSignature {
        parameters,
        result,
        variadic: false,
    })
}
