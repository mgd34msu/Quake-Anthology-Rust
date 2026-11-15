// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC runner subset.
//! Port of `src/compat/qc/` statement tables.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuakeCType {
    Void,
    Float,
    Vector,
    String,
    Entity,
    Function,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuakeCField {
    pub name: String,
    pub field_type: QuakeCType,
    pub offset: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuakeCStatement {
    Done,
    Return,
    StoreP,
    LoadP,
    Add,
    Call,
}

#[derive(Debug, Clone)]
pub enum QuakeCFault {
    UnknownStatement(u32),
    BadField(String),
    StackUnderflow,
}

/// Tiny statement interpreter over a Vec<i32> object store.
pub struct QuakeC {
    fields: Vec<QuakeCField>,
    globals: Vec<i32>,
}

impl QuakeC {
    pub fn new(fields: Vec<QuakeCField>, global_count: usize) -> Self {
        Self {
            fields,
            globals: vec![0i32; global_count],
        }
    }

    pub fn field_offset(&self, name: &str) -> Option<usize> {
        self.fields
            .iter()
            .find(|f| f.name == name)
            .map(|f| f.offset)
    }

    /// Executes one statement. `a/b/c` are raw operands.
    pub fn execute(
        &mut self,
        statement: &QuakeCStatement,
        a: i32,
        b: i32,
        c: i32,
    ) -> Result<i32, QuakeCFault> {
        match statement {
            QuakeCStatement::Done | QuakeCStatement::Return => Ok(a),
            QuakeCStatement::StoreP => {
                let offset = a as usize;
                if offset >= self.globals.len() {
                    return Err(QuakeCFault::BadField("store out of bounds".to_string()));
                }
                self.globals[offset] = b;
                Ok(c)
            }
            QuakeCStatement::LoadP => {
                let offset = a as usize;
                if offset >= self.globals.len() {
                    return Err(QuakeCFault::BadField("load out of bounds".to_string()));
                }
                Ok(self.globals[offset])
            }
            QuakeCStatement::Add => Ok(a.wrapping_add(b)),
            QuakeCStatement::Call => Ok(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_and_load_round_trips() {
        let mut quakec = QuakeC::new(
            vec![QuakeCField {
                name: "health".to_string(),
                field_type: QuakeCType::Float,
                offset: 0,
            }],
            4,
        );
        assert_eq!(quakec.field_offset("health"), Some(0));
        quakec.execute(&QuakeCStatement::StoreP, 0, 100, 0).unwrap();
        assert_eq!(
            quakec.execute(&QuakeCStatement::LoadP, 0, 0, 0).unwrap(),
            100
        );
        assert_eq!(quakec.execute(&QuakeCStatement::Add, 2, 3, 0).unwrap(), 5);
    }
}
