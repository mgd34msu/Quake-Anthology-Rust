// SPDX-License-Identifier: GPL-2.0-or-later
//! MD5 text grammar from q2repro models.c.
//! Port of `src/formats/q3-model/text.ts`.

/// `ModelTextError` in `formats/q3-model/text.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelTextError {
    pub source: String,
    pub offset: usize,
    pub message: String,
}

impl ModelTextError {
    pub fn new(source: &str, offset: usize, message: impl Into<String>) -> ModelTextError {
        ModelTextError {
            source: source.to_string(),
            offset,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for ModelTextError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{}:{}: {}",
            self.source, self.offset, self.message
        )
    }
}

impl std::error::Error for ModelTextError {}

/// `ModelTokens` in `formats/q3-model/text.ts`.
pub struct ModelTokens {
    offset: usize,
    text: String,
    source: String,
}

impl ModelTokens {
    pub fn new(text: &str, source: &str) -> ModelTokens {
        ModelTokens {
            offset: 0,
            text: text.to_string(),
            source: source.to_string(),
        }
    }

    pub fn fail(&self, message: impl Into<String>) -> ModelTextError {
        ModelTextError::new(&self.source, self.offset, message)
    }

    pub fn next(&mut self) -> Result<Option<String>, ModelTextError> {
        while self.offset < self.text.len() {
            let character = self.text[self.offset..].chars().next().unwrap();
            if character.is_whitespace() {
                self.offset += character.len_utf8();
                continue;
            }
            if self.text[self.offset..].starts_with("//") {
                let tail = &self.text[self.offset + 2..];
                match tail.find('\n') {
                    Some(end) => self.offset += 2 + end + 1,
                    None => self.offset = self.text.len(),
                }
                continue;
            }
            if self.text[self.offset..].starts_with("/*") {
                let tail = &self.text[self.offset + 2..];
                match tail.find("*/") {
                    Some(end) => {
                        self.offset += 2 + end + 2;
                    }
                    None => return Err(self.fail("unterminated comment")),
                }
                continue;
            }
            break;
        }
        if self.offset == self.text.len() {
            return Ok(None);
        }
        let start = self.offset;
        let first = self.text[start..].chars().next().unwrap();
        self.offset += first.len_utf8();
        if first == '"' {
            let rest = &self.text[self.offset..];
            match rest.find('"') {
                Some(end) => {
                    let result = rest[..end].to_string();
                    self.offset += end + 1;
                    return Ok(Some(result));
                }
                None => return Err(self.fail("unterminated quoted token")),
            }
        }
        if "{}()".contains(first) {
            return Ok(Some(first.to_string()));
        }
        let mut end = self.offset;
        while end < self.text.len() {
            let character = self.text[end..].chars().next().unwrap();
            if character.is_whitespace() || "{}()".contains(character) {
                break;
            }
            end += character.len_utf8();
        }
        let result = self.text[start..end].to_string();
        self.offset = end;
        Ok(Some(result))
    }

    pub fn token(&mut self) -> Result<String, ModelTextError> {
        self.next()?
            .ok_or_else(|| self.fail("unexpected end of model text"))
    }

    pub fn expect(&mut self, expected: &str) -> Result<(), ModelTextError> {
        let actual = self.token()?;
        if actual != expected {
            return Err(self.fail(format!("expected {:?}, got {:?}", expected, actual)));
        }
        Ok(())
    }

    pub fn number(&mut self) -> Result<f64, ModelTextError> {
        let token = self.token()?;
        let value: f64 = token
            .parse()
            .map_err(|_| self.fail(format!("invalid number {:?}", token)))?;
        if token.is_empty() || !value.is_finite() {
            return Err(self.fail(format!("invalid number {:?}", token)));
        }
        Ok(value)
    }

    pub fn float(&mut self) -> Result<f64, ModelTextError> {
        let value = self.number()?;
        let value = (value as f32) as f64;
        if !value.is_finite() {
            return Err(self.fail("number exceeds binary32"));
        }
        Ok(value)
    }

    pub fn integer(&mut self, minimum: i64, maximum: i64) -> Result<i64, ModelTextError> {
        let value = self.number()?;
        if value.fract() != 0.0 || value < minimum as f64 || value > maximum as f64 {
            return Err(self.fail(format!("integer {value} outside {minimum}..{maximum}")));
        }
        Ok(value as i64)
    }

    pub fn vector(&mut self) -> Result<ModelVector, ModelTextError> {
        self.expect("(")?;
        let x = self.float()?;
        let y = self.float()?;
        let z = self.float()?;
        self.expect(")")?;
        Ok(ModelVector { x, y, z })
    }

    pub fn end(&mut self) -> Result<(), ModelTextError> {
        if self.next()?.is_some() {
            return Err(self.fail("unexpected trailing token"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ModelVector {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// `at` in `formats/q3-model/text.ts`.
pub fn at<T>(values: &[T], index: usize, label: &str) -> Result<T, String>
where
    T: Clone,
{
    match values.get(index) {
        Some(value) => Ok(value.clone()),
        None => Err(format!("Missing {label} {index}")),
    }
}

/// `indexedRecords` in `formats/q3-model/text.ts`.
pub fn indexed_records<T, F>(
    tokens: &mut ModelTokens,
    count: usize,
    kind: &str,
    read: F,
) -> Result<Vec<T>, ModelTextError>
where
    F: FnMut(&mut ModelTokens) -> Result<T, ModelTextError>,
{
    let mut read = read;
    let mut records: Vec<Option<T>> = Vec::new();
    records.resize_with(count, || None);
    for _ in 0..count {
        tokens.expect(kind)?;
        let index = tokens.integer(0, count as i64 - 1)? as usize;
        if records[index].is_some() {
            return Err(tokens.fail(format!("duplicate {kind} {index}")));
        }
        records[index] = Some(read(tokens)?);
    }
    let mut results: Vec<T> = Vec::with_capacity(count);
    for (index, record) in records.into_iter().enumerate() {
        match record {
            Some(value) => results.push(value),
            None => return Err(tokens.fail(format!("missing {kind} {index}"))),
        }
    }
    Ok(results)
}
