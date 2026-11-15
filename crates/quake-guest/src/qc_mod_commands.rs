// SPDX-License-Identifier: GPL-2.0-or-later
//! QC console command lowering.
//! Pure core of `qcConsoleCall` from `src/compat/qc/mod-commands.ts`:
//! argument-index resolution against argv, arguments-text, and the
//! argument-count shortcut, with `nativeAtof` for float arguments.

use quake_core::native_atof;

/// Console value declaration.
#[derive(Clone, Debug, PartialEq)]
pub enum ConsoleValue {
    Argument { index: i64, kind: ValueKind },
    ArgumentsText,
    ArgumentCount,
    Literal(Value),
}

/// Console argument type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueKind {
    String,
    Float,
}

/// Resolved call argument.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    String(String),
    Float(f64),
}

/// Console command declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct ConsoleCommand {
    pub function: String,
    pub arguments: Vec<ConsoleValue>,
    pub globals: Vec<(String, ConsoleValue)>,
}

/// Lowered source call.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceCall {
    pub function: String,
    pub arguments: Vec<Value>,
    pub globals: Vec<(String, Value)>,
}

/// `qcConsoleCall`: resolves value declarations against argv.
pub fn qc_console_call(command: &ConsoleCommand, argv: &[String], args_text: &str) -> Result<SourceCall, String> {
    fn resolve(value: &ConsoleValue, argv: &[String], args_text: &str) -> Result<Value, String> {
        match value {
            ConsoleValue::Argument { index, kind } => {
                let index = *index;
                if index < 0 {
                    return Err("Mod console argument index must be nonnegative".to_string());
                }
                let text = argv.get(index as usize).cloned().unwrap_or_default();
                Ok(match kind {
                    ValueKind::String => Value::String(text),
                    ValueKind::Float => Value::Float(native_atof(&text)),
                })
            }
            ConsoleValue::ArgumentsText => Ok(Value::String(args_text.to_string())),
            ConsoleValue::ArgumentCount => Ok(Value::Float(argv.len() as f64)),
            ConsoleValue::Literal(value) => Ok(value.clone()),
        }
    }
    let mut arguments = Vec::with_capacity(command.arguments.len());
    for value in &command.arguments {
        arguments.push(resolve(value, argv, args_text)?);
    }
    let mut globals = Vec::with_capacity(command.globals.len());
    for (name, value) in &command.globals {
        globals.push((name.clone(), resolve(value, argv, args_text)?));
    }
    Ok(SourceCall { function: command.function.clone(), arguments, globals })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command() -> ConsoleCommand {
        ConsoleCommand {
            function: "give".to_string(),
            arguments: vec![
                ConsoleValue::Argument { index: 0, kind: ValueKind::String },
                ConsoleValue::Argument { index: 1, kind: ValueKind::Float },
                ConsoleValue::ArgumentsText,
                ConsoleValue::ArgumentCount,
                ConsoleValue::Literal(Value::String("fixed".to_string())),
            ],
            globals: vec![("self".to_string(), ConsoleValue::ArgumentCount)],
        }
    }

    #[test]
    fn resolves_all_value_kinds() {
        let argv = vec!["health".to_string(), "25".to_string()];
        let call = qc_console_call(&command(), &argv, "health 25").unwrap();
        assert_eq!(call.function, "give");
        assert_eq!(call.arguments[0], Value::String("health".to_string()));
        assert_eq!(call.arguments[1], Value::Float(25.0));
        assert_eq!(call.arguments[2], Value::String("health 25".to_string()));
        assert_eq!(call.arguments[3], Value::Float(2.0));
        assert_eq!(call.arguments[4], Value::String("fixed".to_string()));
        assert_eq!(call.globals, vec![("self".to_string(), Value::Float(2.0))]);
    }

    #[test]
    fn missing_argv_reads_empty() {
        let call = qc_console_call(&command(), &[], "").unwrap();
        assert_eq!(call.arguments[0], Value::String(String::new()));
        assert_eq!(call.arguments[1], Value::Float(0.0));
        assert_eq!(call.arguments[3], Value::Float(0.0));
    }

    #[test]
    fn negative_index_rejected() {
        let mut command = command();
        command.arguments[0] = ConsoleValue::Argument { index: -1, kind: ValueKind::String };
        assert_eq!(qc_console_call(&command, &[], "").unwrap_err(), "Mod console argument index must be nonnegative");
    }

    #[test]
    fn float_resolves_with_native_atof() {
        let mut command = command();
        command.arguments = vec![
            ConsoleValue::Argument { index: 0, kind: ValueKind::Float },
            ConsoleValue::Argument { index: 1, kind: ValueKind::Float },
        ];
        let argv = vec!["1.5x".to_string(), "abc".to_string()];
        let call = qc_console_call(&command, &argv, "").unwrap();
        assert_eq!(call.arguments[0], Value::Float(1.5));
        assert_eq!(call.arguments[1], Value::Float(0.0));
    }
}
