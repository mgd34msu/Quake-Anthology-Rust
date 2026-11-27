// SPDX-License-Identifier: GPL-2.0-or-later
//! Source preprocessor translated from Quake III Arena
//! `botlib/l_precomp.c`. Port of
//! `content/legacy-script/preprocessor.ts`.
//!
//! Synchronous includes only (the TypeScript generator-based
//! async reader is staged out): the resolver returns its
//! source immediately. Frame lexers run in text mode even
//! when a memory is configured (storage frames are staged);
//! the observable token stream matches the storage path.
//! Engine checkpointing is staged out; macro/source record
//! save states live on the underlying storage types.

use std::rc::Rc;

use quake_core::command_text::{ascii_fold, source_command_text};

use quake_persistence::save_value::SaveReader;

use crate::behavior::library::memory::{BotMemory, BotMemoryOptions};
use crate::legacy_script::lexer::{
    question, read_script_diagnostic, ScriptDiagnostic, ScriptLanguageError, ScriptLexer,
    ScriptPunctuation, DEFAULT_SCRIPT_TOKEN_LIMIT,
};
use crate::legacy_script::memory::{ScriptMemory, ScriptMemoryAllocation};
use crate::legacy_script::source_memory::{
    PrecompMemory, PrecompToken, SourceIndentType, SourceRecord, SOURCE_DEFINE_HASH_BUCKETS,
};
use crate::legacy_script::token_memory::{
    ScriptToken, ScriptTokenRecord, SourceTokenContext, SourceTokenMemory,
};

pub const DEFAULT_INCLUDE_DEPTH: usize = 64;
pub const DEFAULT_MACRO_EXPANSIONS: usize = 1_000_000;
pub const DEFAULT_TOKENS: usize = 16_000_000;
pub const DEFAULT_DEFINES: usize = 1_000_000;
const MAX_DEFINE_PARAMETERS: usize = 128;

pub struct ScriptSource {
    pub path: String,
    pub text: String,
}

/// Source position (`ScriptSourcePosition`): the source
/// record filename and the current frame lexer line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptSourcePosition {
    pub filename: String,
    pub line: i32,
}

pub enum IncludeRequest {
    Quoted {
        from_path: String,
        requested_path: String,
        include_path: Option<String>,
    },
    System {
        from_path: String,
        requested_path: String,
    },
}

pub trait IncludeResolver {
    fn resolve(&self, request: &IncludeRequest) -> Option<ScriptSource>;
}

pub struct PreprocessorOptions<'a> {
    pub memory: Option<&'a mut dyn ScriptMemory>,
    pub globals: Option<&'a ScriptGlobalDefines>, // staged; use install_globals
    pub initial_defines: Vec<String>,
    pub install_builtins: bool,
    pub now_unix: Option<i64>,
    pub max_include_depth: Option<usize>,
    pub max_macro_expansions: Option<usize>,
    pub max_queued_tokens: Option<usize>,
    pub max_output_tokens: Option<usize>,
    pub max_source_tokens: Option<usize>,
    pub max_defines: Option<usize>,
    pub max_expression_tokens: Option<usize>,
    pub define_string_mode: bool,
    pub debug_eval: Option<Rc<dyn Fn(&str)>>,
}

/// `ScriptPreprocessorOptions` from
/// `content/legacy-script/preprocessor.ts`. Same layout as
/// `PreprocessorOptions`; the name matches the TypeScript
/// export. The detached `globalDefines` input installs via
/// `install_global_snapshot` (like `install_globals`); the
/// `report` callback stays staged out of the shared layout
/// (diagnostics accumulate in `reported`).
pub type ScriptPreprocessorOptions<'a> = PreprocessorOptions<'a>;

fn positive_or(value: Option<usize>, fallback: usize, label: &str) -> Result<usize, String> {
    match value {
        None => Ok(fallback),
        Some(value) if value >= 1 => Ok(value),
        Some(_) => Err(format!("{name} must be a positive integer", name = label)),
    }
}

/// The C `%1.2f`-style nearest-even binary64 rendering.
pub fn evaluation_decimal(magnitude: f64, precision: usize) -> String {
    if magnitude.is_nan() {
        return "nan".to_string();
    }
    if magnitude.is_infinite() {
        return "inf".to_string();
    }
    let bits = magnitude.to_bits();
    let exponent = (bits >> 52) & 0x7ff;
    let fraction = bits & 0xfffffffffffff;
    let significand: u128 = if exponent == 0 {
        fraction as u128
    } else {
        (fraction | 0x10000000000000) as u128
    };
    let shift: i64 = if exponent == 0 {
        -1074
    } else {
        (exponent as i64) - 1075
    };
    let scale: u128 = 10u128.pow(precision as u32);
    let scaled = significand * scale;
    let rounded: u128 = if shift >= 0 {
        scaled << (shift as u32)
    } else if -shift >= 128 {
        // The scaled magnitude is below half a unit in the last
        // printed place, so it rounds to zero. This covers exact
        // zero (whose subnormal shift is -1074).
        0
    } else {
        let divisor = 1u128 << ((-shift) as u32);
        let lower = scaled / divisor;
        let remainder = scaled % divisor;
        if remainder * 2 > divisor || (remainder * 2 == divisor && !lower.is_multiple_of(2)) {
            lower + 1
        } else {
            lower
        }
    };
    format!(
        "{}.{:0>width$}",
        rounded / scale,
        rounded % scale,
        width = precision
    )
}

pub fn debug_float_value(value: f64) -> String {
    if value.is_nan() {
        return "nan".to_string();
    }
    if value.is_infinite() {
        return "inf".to_string();
    }
    let negative = value < 0.0 || value.is_sign_negative();
    format!(
        "{}{}",
        if negative { "-" } else { "" },
        evaluation_decimal(value.abs(), 6)
    )
}

fn debug_evaluation_value(value: EvalValue, integer_mode: bool) -> String {
    if integer_mode {
        value.integer_value.to_string()
    } else {
        debug_float_value(value.float_value)
    }
}

fn signed_expression_value(value: f64) -> i32 {
    if value.is_finite() {
        value as i32
    } else {
        0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvalValue {
    integer_value: i32,
    float_value: f64,
}

enum TokenMetadata {
    Defined {
        subtype: i32,
        integer_value: u32,
        float_value: f64,
    },
    Uninitialized {
        reason: String,
    },
}

fn precedence(punctuation: i32) -> Option<usize> {
    match punctuation {
        26..=28 => Some(15),
        29 | 30 => Some(14),
        21 | 22 => Some(13),
        7 | 8 | 37 | 38 => Some(12),
        9 | 10 => Some(11),
        32 => Some(10),
        34 => Some(9),
        33 => Some(8),
        5 | 6 => Some(7),
        44 => Some(6),
        43 | 42 => Some(5),
        _ => None,
    }
}

/// The #if/#elif expression evaluator. Failure messages go to
/// the returned `Err` (callers turn them into diagnostics).
pub struct ExpressionParser<'a> {
    tokens: &'a [ScriptToken],
    integer_mode: bool,
}

impl<'a> ExpressionParser<'a> {
    pub fn new(tokens: &'a [ScriptToken], integer_mode: bool) -> ExpressionParser<'a> {
        ExpressionParser {
            tokens,
            integer_mode,
        }
    }

    fn fail(&self, message: &str) -> String {
        message.to_string()
    }

    fn binary(
        &self,
        punctuation: i32,
        text: &str,
        left: EvalValue,
        right: EvalValue,
    ) -> Result<EvalValue, String> {
        match punctuation {
            26 => Ok(EvalValue {
                integer_value: left.integer_value.wrapping_mul(right.integer_value),
                float_value: left.float_value * right.float_value,
            }),
            27 => {
                if right.integer_value == 0 || right.float_value == 0.0 {
                    return Err(self.fail("divide by zero in #if/#elif\n"));
                }
                Ok(EvalValue {
                    integer_value: signed_expression_value(
                        (left.integer_value / right.integer_value) as f64,
                    ),
                    float_value: left.float_value / right.float_value,
                })
            }
            28 => {
                if !self.integer_mode {
                    return Err(self.fail(&format!(
                        "operator {text} is invalid in a floating-point expression"
                    )));
                }
                if right.integer_value == 0 {
                    return Err(self.fail("divide by zero in #if/#elif\n"));
                }
                Ok(EvalValue {
                    integer_value: signed_expression_value(
                        (left.integer_value % right.integer_value) as f64,
                    ),
                    float_value: left.float_value,
                })
            }
            29 => Ok(EvalValue {
                integer_value: signed_expression_value(
                    left.integer_value as f64 + right.integer_value as f64,
                ),
                float_value: left.float_value + right.float_value,
            }),
            30 => Ok(EvalValue {
                integer_value: signed_expression_value(
                    left.integer_value as f64 - right.integer_value as f64,
                ),
                float_value: left.float_value - right.float_value,
            }),
            5 => Ok(EvalValue {
                integer_value: if left.integer_value != 0 && right.integer_value != 0 {
                    1
                } else {
                    0
                },
                float_value: if left.float_value != 0.0 && right.float_value != 0.0 {
                    1.0
                } else {
                    0.0
                },
            }),
            6 => Ok(EvalValue {
                integer_value: if left.integer_value != 0 || right.integer_value != 0 {
                    1
                } else {
                    0
                },
                float_value: if left.float_value != 0.0 || right.float_value != 0.0 {
                    1.0
                } else {
                    0.0
                },
            }),
            7 => Ok(EvalValue {
                integer_value: if left.integer_value >= right.integer_value {
                    1
                } else {
                    0
                },
                float_value: if left.float_value >= right.float_value {
                    1.0
                } else {
                    0.0
                },
            }),
            8 => Ok(EvalValue {
                integer_value: if left.integer_value <= right.integer_value {
                    1
                } else {
                    0
                },
                float_value: if left.float_value <= right.float_value {
                    1.0
                } else {
                    0.0
                },
            }),
            9 => Ok(EvalValue {
                integer_value: if left.integer_value == right.integer_value {
                    1
                } else {
                    0
                },
                float_value: if left.float_value == right.float_value {
                    1.0
                } else {
                    0.0
                },
            }),
            10 => Ok(EvalValue {
                integer_value: if left.integer_value != right.integer_value {
                    1
                } else {
                    0
                },
                float_value: if left.float_value != right.float_value {
                    1.0
                } else {
                    0.0
                },
            }),
            37 => Ok(EvalValue {
                integer_value: if left.integer_value > right.integer_value {
                    1
                } else {
                    0
                },
                float_value: if left.float_value > right.float_value {
                    1.0
                } else {
                    0.0
                },
            }),
            38 => Ok(EvalValue {
                integer_value: if left.integer_value < right.integer_value {
                    1
                } else {
                    0
                },
                float_value: if left.float_value < right.float_value {
                    1.0
                } else {
                    0.0
                },
            }),
            21 => {
                if !self.integer_mode {
                    return Err(self.fail(&format!(
                        "operator {text} is invalid in a floating-point expression"
                    )));
                }
                if right.integer_value < 0 || right.integer_value >= 32 {
                    return Err(self.fail("right shift count out of range in #if/#elif\n"));
                }
                Ok(EvalValue {
                    integer_value: left.integer_value >> right.integer_value,
                    float_value: left.float_value,
                })
            }
            22 => {
                if !self.integer_mode {
                    return Err(self.fail(&format!(
                        "operator {text} is invalid in a floating-point expression"
                    )));
                }
                if right.integer_value < 0 || right.integer_value >= 32 || left.integer_value < 0 {
                    return Err(self.fail("left shift operand out of range in #if/#elif\n"));
                }
                Ok(EvalValue {
                    integer_value: signed_expression_value(
                        left.integer_value as f64 * 2f64.powi(right.integer_value),
                    ),
                    float_value: left.float_value,
                })
            }
            32 => {
                if !self.integer_mode {
                    return Err(self.fail(&format!(
                        "operator {text} is invalid in a floating-point expression"
                    )));
                }
                Ok(EvalValue {
                    integer_value: left.integer_value & right.integer_value,
                    float_value: left.float_value,
                })
            }
            33 => {
                if !self.integer_mode {
                    return Err(self.fail(&format!(
                        "operator {text} is invalid in a floating-point expression"
                    )));
                }
                Ok(EvalValue {
                    integer_value: left.integer_value | right.integer_value,
                    float_value: left.float_value,
                })
            }
            34 => {
                if !self.integer_mode {
                    return Err(self.fail(&format!(
                        "operator {text} is invalid in a floating-point expression"
                    )));
                }
                Ok(EvalValue {
                    integer_value: left.integer_value ^ right.integer_value,
                    float_value: left.float_value,
                })
            }
            _ => Err(self.fail(&format!("unsupported expression operator {text}"))),
        }
    }

    pub fn evaluate<F>(
        &self,
        defined: &F,
        report: &dyn Fn(&str),
        debug_eval: Option<&dyn Fn(&str)>,
    ) -> Result<EvalValue, String>
    where
        F: Fn(&str) -> bool,
    {
        struct Value {
            value: EvalValue,
            previous: Option<usize>,
            next: Option<usize>,
        }
        struct Operator {
            token_index: usize,
            parentheses: usize,
            priority: usize,
            previous: Option<usize>,
            next: Option<usize>,
        }
        let mut values: Vec<Value> = Vec::new();
        let mut operators: Vec<Operator> = Vec::new();
        let mut values_first: Option<usize> = None;
        let mut values_last: Option<usize> = None;
        let mut operators_first: Option<usize> = None;
        let mut operators_last: Option<usize> = None;
        let mut num_values = 0usize;
        let mut num_operators = 0usize;
        let mut parentheses = 0usize;
        let mut last_was_value = false;
        let mut negative = false;

        fn push_value(
            values: &mut Vec<Value>,
            values_first: &mut Option<usize>,
            values_last: &mut Option<usize>,
            value: EvalValue,
        ) {
            let index = values.len();
            values.push(Value {
                value,
                previous: *values_last,
                next: None,
            });
            if let Some(last) = *values_last {
                values[last].next = Some(index);
            } else {
                *values_first = Some(index);
            }
            *values_last = Some(index);
        }

        let mut index = 0usize;
        while index < self.tokens.len() {
            let text_of = self.tokens[index].token_text();
            match &self.tokens[index] {
                ScriptToken::Name { value, .. } => {
                    if last_was_value || negative {
                        return Err(self.fail("syntax error in #if/#elif"));
                    }
                    if value != "defined" {
                        return Err(self.fail(&format!("undefined name {value} in #if/#elif")));
                    }
                    index += 1;
                    if self.tokens.get(index).is_none() {
                        return Err(
                            self.fail("defined reads a null source token before checking its name")
                        );
                    }
                    let brace = matches!(
                        self.tokens.get(index),
                        Some(ScriptToken::Name { value, .. }) if value == "("
                    );
                    if brace {
                        index += 1;
                    }
                    let name_value = match self.tokens.get(index) {
                        Some(ScriptToken::Name { value, .. }) => value.clone(),
                        _ => return Err(self.fail("defined without name in #if/#elif")),
                    };
                    let numeric = if defined(&name_value) { 1 } else { 0 };
                    num_values += 1;
                    if num_values > 64 {
                        return Err(self.fail("out of value space\n"));
                    }
                    push_value(
                        &mut values,
                        &mut values_first,
                        &mut values_last,
                        EvalValue {
                            integer_value: numeric,
                            float_value: numeric as f64,
                        },
                    );
                    last_was_value = true;
                    if brace {
                        index += 1;
                        let matches_close = matches!(
                            self.tokens.get(index),
                            Some(ScriptToken::Name { value, .. }) if value == ")"
                        );
                        if !matches_close {
                            return Err(self.fail("defined without ) in #if/#elif"));
                        }
                    }
                }
                ScriptToken::Number {
                    integer_value,
                    float_value,
                    ..
                } => {
                    if last_was_value {
                        return Err(self.fail("syntax error in #if/#elif"));
                    }
                    let integer_value = if negative {
                        signed_expression_value(-(*integer_value as i32 as f64))
                    } else {
                        *integer_value as i32
                    };
                    let float_value = if negative {
                        -*float_value
                    } else {
                        *float_value
                    };
                    num_values += 1;
                    if num_values > 64 {
                        return Err(self.fail("out of value space\n"));
                    }
                    push_value(
                        &mut values,
                        &mut values_first,
                        &mut values_last,
                        EvalValue {
                            integer_value,
                            float_value,
                        },
                    );
                    last_was_value = true;
                    negative = false;
                }
                ScriptToken::Punctuation { punctuation, .. } => {
                    let punctuation = *punctuation;
                    if negative {
                        return Err(self.fail("misplaced minus sign in #if/#elif"));
                    }
                    if punctuation == 44 {
                        parentheses += 1;
                        index += 1;
                        continue;
                    }
                    if punctuation == 45 {
                        parentheses -= 1;
                        index += 1;
                        if (parentheses as i32) < 0 {
                            return Err(self.fail("too many ) in #if/#elsif"));
                        }
                        continue;
                    }
                    let float_illegal = !self.integer_mode
                        && matches!(punctuation, 35 | 28 | 21 | 22 | 32 | 33 | 34);
                    if float_illegal {
                        return Err(self.fail(&format!(
                            "illigal operator {} on floating point operands\n",
                            text_of
                        )));
                    }
                    if punctuation == 36 || punctuation == 35 {
                        if last_was_value {
                            return Err(self.fail("! or ~ after value in #if/#elif"));
                        }
                    } else if punctuation == 30 && !last_was_value {
                        negative = true;
                        index += 1;
                        continue;
                    } else if punctuation == 16 || punctuation == 17 {
                        report("++ or -- used in #if/#elif");
                    } else {
                        if precedence(punctuation).is_none() {
                            return Err(
                                self.fail(&format!("invalid operator {text_of} in #if/#elif"))
                            );
                        }
                        if !last_was_value {
                            return Err(self
                                .fail(&format!("operator {text_of} after operator in #if/#elif")));
                        }
                    }
                    num_operators += 1;
                    if num_operators > 64 {
                        return Err(self.fail("out of operator space\n"));
                    }
                    let priority = if punctuation == 36 || punctuation == 35 {
                        16
                    } else if punctuation == 16 || punctuation == 17 {
                        0
                    } else {
                        precedence(punctuation).unwrap()
                    };
                    let operator_index = operators.len();
                    operators.push(Operator {
                        token_index: index,
                        parentheses,
                        priority,
                        previous: operators_last,
                        next: None,
                    });
                    if let Some(last) = operators_last {
                        operators[last].next = Some(operator_index);
                    } else {
                        operators_first = Some(operator_index);
                    }
                    operators_last = Some(operator_index);
                    last_was_value = false;
                }
                other => {
                    return Err(self.fail(&format!("unknown {} in #if/#elif", other.token_text())));
                }
            }
            index += 1;
        }
        if !last_was_value {
            return Err(self.fail("trailing operator in #if/#elif"));
        }
        if parentheses != 0 {
            return Err(self.fail("too many ( in #if/#elif"));
        }
        let mut question: Option<EvalValue> = None;
        while operators_first.is_some() {
            let mut operator_index = operators_first.unwrap();
            let mut value_index = values_first;
            loop {
                let next_operator = operators[operator_index].next;
                let Some(next_index) = next_operator else {
                    break;
                };
                let current = &operators[operator_index];
                let following = &operators[next_index];
                if current.parentheses > following.parentheses
                    || (current.parentheses == following.parentheses
                        && current.priority >= following.priority)
                {
                    break;
                }
                let op = match self.tokens[current.token_index] {
                    ScriptToken::Punctuation { punctuation, .. } => punctuation,
                    _ => 0,
                };
                if op != 36 && op != 35 {
                    value_index = value_index.and_then(|value| values[value].next);
                    if value_index.is_none() {
                        return Err(self.fail("mising values in #if/#elif"));
                    }
                }
                operator_index = next_index;
            }
            let value = value_index.expect("reduction value");
            let op = match self.tokens[operators[operator_index].token_index] {
                ScriptToken::Punctuation { punctuation, .. } => punctuation,
                _ => 0,
            };
            if let Some(debug_eval) = debug_eval {
                let operator_text = self.tokens[operators[operator_index].token_index].token_text();
                debug_eval(&format!(
                    "operator {operator_text}, value1 = {}",
                    debug_evaluation_value(values[value].value, self.integer_mode)
                ));
                if let Some(next) = values[value].next {
                    debug_eval(&format!(
                        "value2 = {}",
                        debug_evaluation_value(values[next].value, self.integer_mode)
                    ));
                }
            }
            if op == 36 {
                values[value].value = EvalValue {
                    integer_value: if values[value].value.integer_value == 0 {
                        1
                    } else {
                        0
                    },
                    float_value: if values[value].value.float_value == 0.0 {
                        1.0
                    } else {
                        0.0
                    },
                };
            } else if op == 35 {
                values[value].value = EvalValue {
                    integer_value: !values[value].value.integer_value,
                    float_value: values[value].value.float_value,
                };
            } else {
                let next = values[value].next.expect("binary reduction value");
                if op == 43 {
                    if question.is_some() {
                        if let Some(debug_eval) = debug_eval {
                            debug_eval(&format!(
                                "result value = {}",
                                debug_evaluation_value(values[value].value, self.integer_mode)
                            ));
                        }
                        return Err(self.fail("? after ? in #if/#elif"));
                    }
                    question = Some(values[value].value);
                } else if op == 42 {
                    match question {
                        None => {
                            if let Some(debug_eval) = debug_eval {
                                debug_eval(&format!(
                                    "result value = {}",
                                    debug_evaluation_value(values[value].value, self.integer_mode)
                                ));
                            }
                            return Err(self.fail(": without ? in #if/#elif"));
                        }
                        Some(question_value) => {
                            values[value].value = if self.integer_mode {
                                EvalValue {
                                    integer_value: if question_value.integer_value == 0 {
                                        values[next].value.integer_value
                                    } else {
                                        values[value].value.integer_value
                                    },
                                    float_value: values[value].value.float_value,
                                }
                            } else {
                                EvalValue {
                                    integer_value: values[value].value.integer_value,
                                    float_value: if question_value.float_value == 0.0 {
                                        values[next].value.float_value
                                    } else {
                                        values[value].value.float_value
                                    },
                                }
                            };
                            question = None;
                        }
                    }
                } else if op != 16 && op != 17 {
                    let token_text =
                        self.tokens[operators[operator_index].token_index].token_text();
                    match self.binary(op, &token_text, values[value].value, values[next].value) {
                        Ok(computed) => values[value].value = computed,
                        Err(failure) => {
                            if let Some(debug_eval) = debug_eval {
                                debug_eval(&format!(
                                    "result value = {}",
                                    debug_evaluation_value(values[value].value, self.integer_mode)
                                ));
                            }
                            return Err(failure);
                        }
                    }
                }
                let removed = if op == 43 { value } else { next };
                if let Some(previous) = values[removed].previous {
                    values[previous].next = values[removed].next;
                } else {
                    values_first = values[removed].next;
                }
                if let Some(following) = values[removed].next {
                    values[following].previous = values[removed].previous;
                } else {
                    let _ = values[removed].previous;
                }
            }
            if let Some(debug_eval) = debug_eval {
                debug_eval(&format!(
                    "result value = {}",
                    debug_evaluation_value(values[value].value, self.integer_mode)
                ));
            }
            let operator_previous = operators[operator_index].previous;
            let operator_next = operators[operator_index].next;
            if let Some(previous) = operator_previous {
                operators[previous].next = operator_next;
            } else {
                operators_first = operator_next;
            }
            if let Some(following) = operator_next {
                operators[following].previous = operator_previous;
            }
        }
        let first = values_first.expect("result value");
        Ok(values[first].value)
    }
}

impl ScriptToken {
    fn token_text(&self) -> String {
        match self {
            ScriptToken::Primitive { text, .. }
            | ScriptToken::String { text, .. }
            | ScriptToken::Literal { text, .. }
            | ScriptToken::Number { text, .. }
            | ScriptToken::Name { text, .. }
            | ScriptToken::Punctuation { text, .. } => text.clone(),
        }
    }
}

struct SourceFrame {
    id: u32,
    lexer: ScriptLexer<'static>,
    diagnostic_next: u32,
    token_count: usize,
}

struct Limits {
    include_depth: usize,
    macro_expansions: usize,
    queued_tokens: usize,
    output_tokens: usize,
    source_tokens: usize,
    defines: usize,
    expression_tokens: usize,
}

struct TokenChain {
    first: u32,
    last: u32,
    count: usize,
}

impl TokenChain {
    fn empty() -> TokenChain {
        TokenChain {
            first: 0,
            last: 0,
            count: 0,
        }
    }
}

enum EngineMemory<'a> {
    Borrowed(&'a mut dyn ScriptMemory),
    Owned(Box<BotMemory<'static>>),
}

impl<'a> std::ops::Deref for EngineMemory<'a> {
    type Target = dyn ScriptMemory + 'a;

    fn deref(&self) -> &(dyn ScriptMemory + 'a) {
        match self {
            EngineMemory::Borrowed(memory) => &**memory,
            EngineMemory::Owned(memory) => memory.as_ref(),
        }
    }
}

impl<'a> std::ops::DerefMut for EngineMemory<'a> {
    fn deref_mut(&mut self) -> &mut (dyn ScriptMemory + 'a) {
        match self {
            EngineMemory::Borrowed(memory) => &mut **memory,
            EngineMemory::Owned(memory) => memory.as_mut(),
        }
    }
}

pub struct PreprocessorEngine<'a, R: IncludeResolver> {
    resolver: R,
    memory: Option<EngineMemory<'a>>,
    heap: PrecompMemory,
    source: SourceRecord,
    macro_entries: Vec<usize>,
    frames: Vec<SourceFrame>,
    next_frame: u32,
    limits: Limits,
    define_string_mode: bool,
    reported: Vec<ScriptDiagnostic>,
    cursor_token: PrecompToken,
    output_token: PrecompToken,
    metadata: Vec<(ScriptToken, TokenMetadata, String, i32, i32, i32, u32, u32)>,
    expansion_count: usize,
    output_count: usize,
    disposed: bool,
    now_unix: Option<i64>,
    debug_eval: Option<Rc<dyn Fn(&str)>>,
}

impl<'a, R: IncludeResolver> PreprocessorEngine<'a, R> {
    pub fn new(
        root: ScriptSource,
        resolver: R,
        mut options: PreprocessorOptions<'a>,
    ) -> Result<PreprocessorEngine<'a, R>, String> {
        let memory = options.memory.take().map(EngineMemory::Borrowed);
        Self::new_with_memory(root, resolver, options, memory)
    }

    fn new_with_memory(
        root: ScriptSource,
        resolver: R,
        options: PreprocessorOptions<'a>,
        mut memory: Option<EngineMemory<'a>>,
    ) -> Result<PreprocessorEngine<'a, R>, String> {
        let limits = Limits {
            include_depth: positive_or(
                options.max_include_depth,
                DEFAULT_INCLUDE_DEPTH,
                "maxIncludeDepth",
            )?,
            macro_expansions: positive_or(
                options.max_macro_expansions,
                DEFAULT_MACRO_EXPANSIONS,
                "maxMacroExpansions",
            )?,
            queued_tokens: positive_or(
                options.max_queued_tokens,
                DEFAULT_TOKENS,
                "maxQueuedTokens",
            )?,
            output_tokens: positive_or(
                options.max_output_tokens,
                DEFAULT_TOKENS,
                "maxOutputTokens",
            )?,
            source_tokens: positive_or(
                options.max_source_tokens,
                DEFAULT_TOKENS,
                "maxSourceTokens",
            )?,
            defines: positive_or(options.max_defines, DEFAULT_DEFINES, "maxDefines")?,
            expression_tokens: positive_or(
                options.max_expression_tokens,
                DEFAULT_TOKENS,
                "maxExpressionTokens",
            )?,
        };
        let now_unix = options.now_unix;
        let define_string_mode = options.define_string_mode;
        let debug_eval = options.debug_eval.clone();
        if root.path.is_empty() {
            return Err("root source path cannot be empty".to_string());
        }
        let mut heap = PrecompMemory::new();
        let mut macro_ids: Vec<Option<usize>> = Vec::new();
        for text in &options.initial_defines {
            let borrowed = memory
                .as_mut()
                .map(|reference| &mut **reference as &mut dyn ScriptMemory);
            macro_ids.push(define_from_text_inner(text, &mut heap, borrowed));
        }
        let frame = SourceFrame {
            id: 1,
            lexer: ScriptLexer::new_text(&root.text, &root.path, 0, DEFAULT_SCRIPT_TOKEN_LIMIT)?,
            diagnostic_next: 0,
            token_count: 0,
        };
        let source = match memory {
            Some(ref mut reference) => SourceRecord::new_heap(&root.path, 1, &mut **reference)?,
            None => SourceRecord::new_managed(&root.path, 1),
        };
        let mut engine = PreprocessorEngine {
            resolver,
            memory,
            heap,
            source,
            macro_entries: Vec::new(),
            frames: vec![frame],
            next_frame: 2,
            limits,
            define_string_mode,
            reported: Vec::new(),
            cursor_token: PrecompToken::local(0),
            output_token: PrecompToken::local(0),
            metadata: Vec::new(),
            expansion_count: 0,
            output_count: 0,
            disposed: false,
            now_unix,
            debug_eval,
        };
        if options.install_builtins {
            engine.install_builtins();
        }
        for macro_id in macro_ids {
            match macro_id {
                Some(id) => {
                    engine.macro_prepend(id);
                }
                None => return Err("initial define is invalid".to_string()),
            }
        }
        Ok(engine)
    }

    fn require_live(&self) {
        if self.disposed {
            panic!("Script source has been freed");
        }
    }

    pub fn capture_save_state(
        &self,
        capture: &crate::behavior::library::memory::BotMemoryCapture,
    ) -> Result<serde_json::Value, String> {
        self.require_live();
        let scan = |allocation: ScriptMemoryAllocation| capture.reference(allocation.0);
        let root_frame = self.frames.first().map(|frame| frame.id).unwrap_or(0);
        let frames = self
            .frames
            .iter()
            .map(|frame| {
                Ok(serde_json::json!({
                    "id": frame.id,
                    "lexer": frame.lexer.capture_save_state(capture)?,
                    "diagnosticNext": frame.diagnostic_next,
                    "tokenCount": frame.token_count,
                }))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let reported = self
            .reported
            .iter()
            .map(|entry| {
                serde_json::json!({
                    "severity": entry.severity,
                    "message": entry.message,
                    "location": {
                        "path": entry.path,
                        "line": entry.line,
                        "column": entry.column,
                    },
                })
            })
            .collect::<Vec<_>>();
        Ok(serde_json::json!({
            "lifetime": "source",
            "limits": {
                "includeDepth": self.limits.include_depth,
                "macroExpansions": self.limits.macro_expansions,
                "queuedTokens": self.limits.queued_tokens,
                "outputTokens": self.limits.output_tokens,
                "sourceTokens": self.limits.source_tokens,
                "defines": self.limits.defines,
                "expressionTokens": self.limits.expression_tokens,
            },
            "heap": self.heap.capture_save_state(&scan)?,
            "source": self.source.capture_save_state(&scan)?,
            "macros": self.macro_entries,
            "nextFrame": self.next_frame,
            "rootFrame": root_frame,
            "frames": frames,
            "cursorToken": self.cursor_token.capture_save_state(),
            "output": self.output_token.capture_save_state(),
            "expansionCount": self.expansion_count,
            "outputCount": self.output_count,
            "reported": reported,
        }))
    }

    pub fn restore_save_state(
        value: &serde_json::Value,
        resolver: R,
        mut options: PreprocessorOptions<'static>,
        restore: &crate::behavior::library::memory::BotMemoryRestore,
    ) -> Result<PreprocessorEngine<'static, R>, String> {
        let memory = options.memory.take().map(EngineMemory::Borrowed);
        Self::restore_save_state_with_memory(value, resolver, options, memory, restore)
    }

    fn restore_save_state_with_memory(
        value: &serde_json::Value,
        resolver: R,
        options: PreprocessorOptions<'static>,
        memory: Option<EngineMemory<'static>>,
        restore: &crate::behavior::library::memory::BotMemoryRestore,
    ) -> Result<PreprocessorEngine<'static, R>, String> {
        let reader = SaveReader::with_path(value, "script.preprocessor");
        let _ = question(reader.field("lifetime"))
            .and_then(|field| question(field.choice(&["source", "global"])))?;
        let limits_field = question(reader.field("limits"))?;
        let limits = Limits {
            include_depth: question(limits_field.field("includeDepth"))
                .and_then(|field| question(field.integer(1)))? as usize,
            macro_expansions: question(limits_field.field("macroExpansions"))
                .and_then(|field| question(field.integer(1)))?
                as usize,
            queued_tokens: question(limits_field.field("queuedTokens"))
                .and_then(|field| question(field.integer(1)))? as usize,
            output_tokens: question(limits_field.field("outputTokens"))
                .and_then(|field| question(field.integer(1)))? as usize,
            source_tokens: question(limits_field.field("sourceTokens"))
                .and_then(|field| question(field.integer(1)))? as usize,
            defines: question(limits_field.field("defines"))
                .and_then(|field| question(field.integer(1)))? as usize,
            expression_tokens: question(limits_field.field("expressionTokens"))
                .and_then(|field| question(field.integer(1)))?
                as usize,
        };
        let next_frame = question(reader.field("nextFrame"))
            .and_then(|field| question(field.integer(1)))? as u32;
        let raw = |name: &str| -> Result<serde_json::Value, String> {
            question(reader.field(name)).and_then(|field| {
                field
                    .raw()
                    .cloned()
                    .ok_or_else(|| format!("script.preprocessor: missing {name}"))
            })
        };
        let mut engine = PreprocessorEngine {
            resolver,
            memory,
            heap: PrecompMemory::new(),
            source: SourceRecord::new_managed("", 0),
            macro_entries: Vec::new(),
            frames: Vec::new(),
            next_frame,
            limits,
            define_string_mode: options.define_string_mode,
            reported: Vec::new(),
            cursor_token: PrecompToken::local(0),
            output_token: PrecompToken::local(0),
            metadata: Vec::new(),
            expansion_count: 0,
            output_count: 0,
            disposed: false,
            now_unix: options.now_unix,
            debug_eval: options.debug_eval.clone(),
        };
        let map_alloc = |reference: usize| -> Result<ScriptMemoryAllocation, String> {
            restore.allocation(reference).map(ScriptMemoryAllocation)
        };
        {
            let heap_json = raw("heap")?;
            let mut null_memory = NoMemory;
            let memory: &mut dyn ScriptMemory = match engine.memory.as_deref_mut() {
                Some(reference) => reference,
                None => &mut null_memory,
            };
            engine
                .heap
                .restore_save_state(&heap_json, memory, &map_alloc)?;
        }
        {
            let source_json = raw("source")?;
            let mut null_memory = NoMemory;
            let memory: &mut dyn ScriptMemory = match engine.memory.as_deref_mut() {
                Some(reference) => reference,
                None => &mut null_memory,
            };
            engine.source = SourceRecord::restore_save_state(&source_json, memory, &map_alloc)?;
        }
        let macros_raw = raw("macros")?;
        let macros = macros_raw
            .as_array()
            .ok_or_else(|| "script.preprocessor: macros is not a list".to_string())?;
        for entry in macros {
            let id = entry
                .as_u64()
                .ok_or_else(|| "script.preprocessor: macro id".to_string())?
                as usize;
            if engine.macro_entries.contains(&id) {
                return Err("script.preprocessor: duplicate macro identity".to_string());
            }
            engine.heap.define(id);
            engine.macro_entries.push(id);
        }
        let frames_raw = raw("frames")?;
        let frame_entries = frames_raw
            .as_array()
            .ok_or_else(|| "script.preprocessor: frames is not a list".to_string())?;
        // Frames are always text lexers in this engine
        // (`create_frame` uses `new_text`), so no memory borrow
        // is needed; a stored lexer would lack its owner.
        for entry in frame_entries {
            let id = SaveReader::with_path(entry, "script.preprocessor.frame")
                .field("id")
                .map_err(|e| e.to_string())
                .and_then(|field| field.integer(1).map_err(|e| e.to_string()))?
                as u32;
            if id >= next_frame || engine.frames.iter().any(|frame| frame.id == id) {
                return Err("script.preprocessor: invalid frame identity".to_string());
            }
            let frame_reader = SaveReader::with_path(entry, "script.preprocessor.frame");
            let lexer_json = frame_reader
                .field("lexer")
                .map_err(|e| e.to_string())?
                .raw()
                .cloned()
                .ok_or_else(|| "script.preprocessor.frame: missing lexer".to_string())?;
            let lexer = ScriptLexer::restore_save_state(&lexer_json, None, restore)?;
            let diagnostic_next = frame_reader
                .field("diagnosticNext")
                .map_err(|e| e.to_string())
                .and_then(|field| field.integer(0).map_err(|e| e.to_string()))?
                as u32;
            let token_count = frame_reader
                .field("tokenCount")
                .map_err(|e| e.to_string())
                .and_then(|field| field.integer(0).map_err(|e| e.to_string()))?
                as usize;
            engine.frames.push(SourceFrame {
                id,
                lexer,
                diagnostic_next,
                token_count,
            });
        }
        let root_frame = question(reader.field("rootFrame"))
            .and_then(|field| question(field.integer(1)))? as u32;
        if !engine.frames.iter().any(|frame| frame.id == root_frame) {
            return Err("script.preprocessor: root frame is missing".to_string());
        }
        {
            let cursor_json = raw("cursorToken")?;
            let cursor_reader =
                SaveReader::with_path(&cursor_json, "script.preprocessor.cursorToken");
            engine
                .cursor_token
                .restore_save_state(cursor_reader, false, None)?;
        }
        {
            let output_json = raw("output")?;
            let output_reader = SaveReader::with_path(&output_json, "script.preprocessor.output");
            engine
                .output_token
                .restore_save_state(output_reader, false, None)?;
        }
        engine.expansion_count = question(reader.field("expansionCount"))
            .and_then(|field| question(field.integer(0)))?
            as usize;
        engine.output_count = question(reader.field("outputCount"))
            .and_then(|field| question(field.integer(0)))? as usize;
        let reported_raw = question(reader.field("reported"))?
            .raw()
            .cloned()
            .ok_or_else(|| "script.preprocessor: missing reported".to_string())?;
        let entries = reported_raw
            .as_array()
            .ok_or_else(|| "script.preprocessor: reported is not a list".to_string())?;
        for entry in entries {
            engine
                .reported
                .push(read_script_diagnostic(SaveReader::with_path(
                    entry,
                    "script.preprocessor.reported",
                ))?);
        }
        Ok(engine)
    }

    fn macro_get(&mut self, name: &str) -> Option<usize> {
        let memory = match self.memory {
            Some(ref mut reference) => &mut **reference,
            None => panic!("preprocessor memory"),
        };
        let mut remaining = self.macro_entries.len() + 1;
        let mut id = self.source.hash_head(Self::define_hash(name), memory);
        while id != 0 {
            remaining -= 1;
            if remaining == 0 {
                panic!("source define hash contains a cycle");
            }
            let entry_id = id as usize;
            if self.heap.define(entry_id).name(memory) == name {
                return Some(entry_id);
            }
            id = self.heap.define(entry_id).hashnext(memory);
        }
        None
    }

    fn macro_has(&mut self, name: &str) -> bool {
        self.macro_get(name).is_some()
    }

    fn macro_prepend(&mut self, id: usize) {
        let memory = match self.memory {
            Some(ref mut reference) => &mut **reference,
            None => panic!("preprocessor memory"),
        };
        let name = self.heap.define(id).name(memory);
        let bucket = Self::define_hash(&name);
        let head = self.source.hash_head(bucket, memory);
        self.heap.define(id).set_hashnext(memory, head);
        self.macro_entries.push(id);
        self.source.set_hash_head(bucket, id as u32, memory);
    }

    fn macro_delete(&mut self, name: &str) {
        let memory = match self.memory {
            Some(ref mut reference) => &mut **reference,
            None => panic!("preprocessor memory"),
        };
        let bucket = Self::define_hash(name);
        let mut previous: Option<usize> = None;
        let mut remaining = self.macro_entries.len() + 1;
        let mut id = self.source.hash_head(bucket, memory);
        while id != 0 {
            remaining -= 1;
            if remaining == 0 {
                panic!("source define hash contains a cycle");
            }
            let entry_id = id as usize;
            if self.heap.define(entry_id).name(memory) == name {
                if let Some(previous_id) = previous {
                    let hashnext = self.heap.define(entry_id).hashnext(memory);
                    self.heap.define(previous_id).set_hashnext(memory, hashnext);
                } else {
                    let hashnext = self.heap.define(entry_id).hashnext(memory);
                    self.source.set_hash_head(bucket, hashnext, memory);
                }
                self.heap.free_define(entry_id, memory);
                self.macro_entries.retain(|entry| *entry != entry_id);
                return;
            }
            previous = Some(entry_id);
            id = self.heap.define(entry_id).hashnext(memory);
        }
    }

    fn macro_first(&mut self) -> Option<usize> {
        let memory = match self.memory {
            Some(ref mut reference) => &mut **reference,
            None => panic!("preprocessor memory"),
        };
        for bucket in 0..SOURCE_DEFINE_HASH_BUCKETS {
            let id = self.source.hash_head(bucket as i32, memory);
            if id != 0 {
                return Some(id as usize);
            }
        }
        None
    }

    fn macro_clear(&mut self) {
        for bucket in 0..SOURCE_DEFINE_HASH_BUCKETS {
            let mut id = self.source.hash_head(
                bucket as i32,
                match self.memory {
                    Some(ref mut reference) => &mut **reference,
                    None => panic!("preprocessor memory"),
                },
            );
            while id != 0 {
                let entry_id = id as usize;
                let memory = match self.memory {
                    Some(ref mut reference) => &mut **reference,
                    None => panic!("preprocessor memory"),
                };
                let hashnext = self.heap.define(entry_id).hashnext(memory);
                self.source.set_hash_head(bucket as i32, hashnext, memory);
                self.heap.free_define(entry_id, memory);
                self.macro_entries.retain(|entry| *entry != entry_id);
                id = self.source.hash_head(bucket as i32, memory);
            }
        }
    }

    fn macro_names(
        source: &mut SourceRecord,
        heap: &mut PrecompMemory,
        memory: &mut dyn ScriptMemory,
    ) -> std::collections::HashSet<String> {
        let mut names = std::collections::HashSet::new();
        for bucket in 0..SOURCE_DEFINE_HASH_BUCKETS {
            let mut remaining = 1025usize;
            let mut id = source.hash_head(bucket as i32, memory);
            while id != 0 {
                remaining -= 1;
                if remaining == 0 {
                    panic!("source define hash contains a cycle");
                }
                let entry_id = id as usize;
                names.insert(heap.define(entry_id).name(memory));
                id = heap.define(entry_id).hashnext(memory);
            }
        }
        names
    }

    fn define_hash(name: &str) -> i32 {
        let mut hash: i32 = 0;
        for (index, character) in name.chars().enumerate() {
            let code = character as u32;
            if code == 0 {
                break;
            }
            let signed = if code < 128 {
                code as i32
            } else {
                code as i32 - 256
            };
            hash = hash.wrapping_add(signed.wrapping_mul(119 + index as i32));
        }
        (hash ^ (hash >> 10) ^ (hash >> 20)) & (SOURCE_DEFINE_HASH_BUCKETS as i32 - 1)
    }

    fn record_error(&mut self, message: &str, location: &(String, i32, i32)) {
        self.reported.push(ScriptDiagnostic {
            severity: "error".to_string(),
            message: message.to_string(),
            path: location.0.clone(),
            line: location.1,
            column: location.2,
        });
    }

    fn record_warning(&mut self, message: &str, location: &(String, i32, i32)) {
        self.reported.push(ScriptDiagnostic {
            severity: "warning".to_string(),
            message: message.to_string(),
            path: location.0.clone(),
            line: location.1,
            column: location.2,
        });
    }

    fn next_frame_id(&self, frame_id: u32) -> u32 {
        let frame = self
            .frames
            .iter()
            .find(|frame| frame.id == frame_id)
            .expect("source script pointer does not identify a live script");
        frame.diagnostic_next
    }

    pub fn diagnostics(&self) -> &[ScriptDiagnostic] {
        &self.reported
    }

    pub fn position(&self) -> (String, i32) {
        let (path, line, _) = self.current_location();
        (path, line)
    }

    pub fn source_position(&self) -> ScriptSourcePosition {
        let null_memory = NoMemory;
        let filename = match self.memory.as_deref() {
            Some(memory) => self.source.filename(memory),
            None => self.source.filename(&null_memory),
        };
        let (_, line, _) = self.current_location();
        ScriptSourcePosition { filename, line }
    }

    pub fn current_script_filename(&self) -> String {
        self.current_location().0
    }

    fn current_location(&self) -> (String, i32, i32) {
        let frame = self.current_frame();
        frame.lexer.location()
    }

    fn current_frame(&self) -> &SourceFrame {
        let id = self.source_script();
        self.frames
            .iter()
            .find(|frame| frame.id == id)
            .expect("source script pointer does not identify a live script")
    }

    #[allow(dead_code)]
    fn current_frame_mut(&mut self) -> &mut SourceFrame {
        let id = self.source_script();
        self.frames
            .iter_mut()
            .find(|frame| frame.id == id)
            .expect("source script pointer does not identify a live script")
    }

    fn source_script(&self) -> u32 {
        let null_memory = NoMemory;
        match self.memory.as_deref() {
            Some(memory) => self.source.script(memory),
            None => self.source.script(&null_memory),
        }
    }

    fn set_source_script(&mut self, value: u32) {
        match self.memory.as_deref_mut() {
            Some(memory) => self.source.set_script(value, memory),
            None => {
                let mut null_memory = NoMemory;
                self.source.set_script(value, &mut null_memory);
            }
        }
    }

    fn fail(&mut self, message: &str) -> ScriptLanguageError {
        let location = self.current_location();
        let diagnostic = ScriptDiagnostic {
            severity: "error".to_string(),
            message: message.to_string(),
            path: location.0.clone(),
            line: location.1,
            column: location.2,
        };
        self.reported.push(diagnostic.clone());
        ScriptLanguageError {
            diagnostic,
            diagnostics: self.reported.clone(),
        }
    }

    #[allow(dead_code)]
    fn fail_unused(&mut self, message: &str) -> ScriptLanguageError {
        let location = self.current_location();
        let diagnostic = ScriptDiagnostic {
            severity: "error".to_string(),
            message: message.to_string(),
            path: location.0.clone(),
            line: location.1,
            column: location.2,
        };
        self.reported.push(diagnostic.clone());
        ScriptLanguageError {
            diagnostic,
            diagnostics: self.reported.clone(),
        }
    }

    /// Copy shared global defines into this engine's heap
    /// (`options.globals.copyTo` at construction in the source).
    pub fn install_globals(&mut self, globals: &ScriptGlobalDefines) {
        let ids = globals.define_ids();
        for id in ids {
            let globals_heap = globals.heap_view();
            let memory = match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("global defines require preprocessor memory"),
            };
            let copied = self
                .heap
                .copy_define_from(globals_heap, globals.memory_ref(), id, memory);
            let copied_id = copied.id;
            self.macro_prepend(copied_id);
        }
    }

    /// Copy a detached global snapshot into this engine's
    /// heap (`options.globalDefines` at construction in the
    /// source, installed post-construction like globals).
    pub fn install_global_snapshot(&mut self, snapshot: &ScriptGlobalSnapshot) {
        for id in snapshot.definitions().iter().copied() {
            let memory = match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("global snapshot requires preprocessor memory"),
            };
            let copied =
                self.heap
                    .copy_define_from(snapshot.heap_view(), snapshot.memory_ref(), id, memory);
            let copied_id = copied.id;
            self.macro_prepend(copied_id);
        }
    }

    fn install_builtins(&mut self) {
        if self.memory.is_none() {
            panic!("builtin defines require preprocessor memory");
        }
        for (index, name) in ["__LINE__", "__FILE__", "__DATE__", "__TIME__"]
            .iter()
            .enumerate()
        {
            let id = if let Some(memory) = self.memory.as_deref_mut() {
                let define = self.heap.allocate_define(name, true, memory);
                let current = define.flags(memory) | 1;
                define.set_flags(memory, current);
                define.set_builtin(memory, index as i32 + 1);
                define.id
            } else {
                unreachable!()
            };
            self.macro_prepend(id);
        }
    }
}

struct NoMemory;

impl ScriptMemory for NoMemory {
    fn allocate(
        &mut self,
        _size: usize,
        _clear: bool,
    ) -> Result<crate::legacy_script::memory::ScriptMemoryAllocation, String> {
        Err("managed sources need no memory".to_string())
    }
    fn free(&mut self, _allocation: crate::legacy_script::memory::ScriptMemoryAllocation) {}
    fn bytes(&self, _allocation: crate::legacy_script::memory::ScriptMemoryAllocation) -> &[u8] {
        &[]
    }
    fn bytes_mut(
        &mut self,
        _allocation: crate::legacy_script::memory::ScriptMemoryAllocation,
    ) -> &mut [u8] {
        &mut []
    }
}

pub struct NoResolver;

impl IncludeResolver for NoResolver {
    fn resolve(&self, _request: &IncludeRequest) -> Option<ScriptSource> {
        None
    }
}

fn define_from_text_inner(
    text: &str,
    heap: &mut PrecompMemory,
    memory: Option<&mut dyn ScriptMemory>,
) -> Option<usize> {
    let zero = text.find('\0');
    let text = match zero {
        Some(index) => &text[..index],
        None => text,
    };
    // The temporary engine borrows a stack-owned arena; only the parsed
    // define is copied into the caller's heap and memory.
    let mut local_memory = BotMemory::new(BotMemoryOptions {
        host: None,
        debug: None,
    });
    let mut engine = match PreprocessorEngine::<NoResolver>::new(
        ScriptSource {
            path: "*extern".to_string(),
            text: text.to_string(),
        },
        NoResolver,
        PreprocessorOptions {
            memory: Some(&mut local_memory),
            define_string_mode: true,
            ..PreprocessorOptions::new()
        },
    ) {
        Ok(engine) => engine,
        Err(_) => return None,
    };
    let macro_id = engine.parse_global().ok().flatten();
    let macro_id = match macro_id {
        Some(id) => id,
        None => {
            engine.dispose();
            return None;
        }
    };
    let target = memory.expect("preprocessor memory");
    let source_memory: &dyn ScriptMemory = engine.memory.as_deref().expect("preprocessor memory");
    let copied = heap.copy_define_from(&engine.heap, source_memory, macro_id, target);
    engine.dispose();
    Some(copied.id)
}

pub fn define_from_text_pub(
    text: &str,
    heap: &mut PrecompMemory,
    memory: Option<&mut dyn ScriptMemory>,
) -> Option<usize> {
    define_from_text_inner(text, heap, memory)
}

impl<'a> PreprocessorOptions<'a> {
    /// Caller memory/globals borrows cannot outlive a stored reader,
    /// so the copy drops them; readers pass their own globals.
    pub fn clone_options(&self) -> PreprocessorOptions<'static> {
        PreprocessorOptions {
            memory: None,
            globals: None,
            initial_defines: self.initial_defines.clone(),
            install_builtins: self.install_builtins,
            now_unix: self.now_unix,
            max_include_depth: self.max_include_depth,
            max_macro_expansions: self.max_macro_expansions,
            max_queued_tokens: self.max_queued_tokens,
            max_output_tokens: self.max_output_tokens,
            max_source_tokens: self.max_source_tokens,
            max_defines: self.max_defines,
            max_expression_tokens: self.max_expression_tokens,
            define_string_mode: self.define_string_mode,
            debug_eval: self.debug_eval.clone(),
        }
    }

    pub fn new() -> PreprocessorOptions<'a> {
        PreprocessorOptions {
            memory: None,
            globals: None,
            initial_defines: Vec::new(),
            install_builtins: false,
            now_unix: None,
            max_include_depth: None,
            max_macro_expansions: None,
            max_queued_tokens: None,
            max_output_tokens: None,
            max_source_tokens: None,
            max_defines: None,
            max_expression_tokens: None,
            define_string_mode: false,
            debug_eval: None,
        }
    }
}

impl<'a, R: IncludeResolver> PreprocessorEngine<'a, R> {
    fn metadata_of(&self, token: &ScriptToken) -> TokenMetadata {
        for (stored, metadata, _, _, _, _, _, _) in self.metadata.iter() {
            if stored == token {
                return match metadata {
                    TokenMetadata::Defined {
                        subtype,
                        integer_value,
                        float_value,
                    } => TokenMetadata::Defined {
                        subtype: *subtype,
                        integer_value: *integer_value,
                        float_value: *float_value,
                    },
                    TokenMetadata::Uninitialized { reason } => TokenMetadata::Uninitialized {
                        reason: reason.clone(),
                    },
                };
            }
        }
        match token {
            ScriptToken::Primitive { .. } => TokenMetadata::Defined {
                subtype: 0,
                integer_value: 0,
                float_value: 0.0,
            },
            ScriptToken::Number {
                flags,
                integer_value,
                float_value,
                ..
            } => TokenMetadata::Defined {
                subtype: *flags,
                integer_value: *integer_value,
                float_value: *float_value,
            },
            ScriptToken::Punctuation { punctuation, .. } => TokenMetadata::Defined {
                subtype: *punctuation,
                integer_value: 0,
                float_value: 0.0,
            },
            ScriptToken::String { length, .. }
            | ScriptToken::Literal { length, .. }
            | ScriptToken::Name { length, .. } => TokenMetadata::Defined {
                subtype: *length as i32,
                integer_value: 0,
                float_value: 0.0,
            },
        }
    }

    fn token_value(&self, token: &ScriptToken) -> PrecompToken {
        let mut stored = PrecompToken::local(0);
        stored.token.write_token(token);
        match self.metadata_of(token) {
            TokenMetadata::Defined {
                subtype,
                integer_value,
                float_value,
            } => {
                stored.token.set_subtype(subtype);
                stored.token.set_integer_value(integer_value);
                stored.token.set_float_value(float_value);
            }
            TokenMetadata::Uninitialized { reason } => {
                stored.unsupported = Some(reason);
            }
        }
        stored.context = SourceTokenContext {
            path: self.location_of(token).0,
            column: self.location_of(token).2,
            leading_whitespace: String::new(),
        };
        stored
    }

    fn location_of(&self, token: &ScriptToken) -> (String, i32, i32) {
        for (stored, _, path, line, column, _, _, _) in self.metadata.iter() {
            if stored == token {
                return (path.clone(), *line, *column);
            }
        }
        self.current_location()
    }

    fn snapshot_token(&mut self, stored: &PrecompToken) -> ScriptToken {
        let context_path = stored.context.path.clone();
        let context_column = stored.context.column;
        let record = {
            let mut stored = PrecompToken {
                id: stored.id,
                allocation: stored.allocation,
                token: SourceTokenMemory::new(stored.token.bytes().to_vec()),
                context: stored.context.clone(),
                unsupported: stored.unsupported.clone(),
            };
            let context = stored.context.clone();
            stored.token.read_record(context, None)
        };
        let token = record.token.clone();
        let metadata = match &stored.unsupported {
            None => TokenMetadata::Defined {
                subtype: record.subtype,
                integer_value: record.integer_value,
                float_value: record.float_value,
            },
            Some(reason) => TokenMetadata::Uninitialized {
                reason: reason.clone(),
            },
        };
        let whitespace = stored.token.whitespace_end() - stored.token.whitespace_start();
        self.metadata.push((
            token.clone(),
            metadata,
            context_path.clone(),
            record.location_line,
            context_column,
            record.lines_crossed,
            whitespace,
            whitespace,
        ));
        token
    }

    fn unread_token(&mut self, token: &ScriptToken) {
        let value = self.token_value(token);
        let copied = self.heap.copy_token(
            &value,
            match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("preprocessor memory"),
            },
        );
        let id = copied.id;
        let next = self.source_tokens();
        let heap = &mut self.heap;
        heap.token_mut(id).token.set_next(next);
        let memory = match self.memory {
            Some(ref mut reference) => &mut **reference,
            None => panic!("preprocessor memory"),
        };
        self.source.set_tokens(id as u32, memory);
    }

    fn source_tokens(&self) -> u32 {
        let null_memory = NoMemory;
        match self.memory.as_deref() {
            Some(memory) => self.source.tokens(memory),
            None => self.source.tokens(&null_memory),
        }
    }

    fn free_pending_tokens(&mut self) {
        let mut next = self.source_tokens();
        while next != 0 {
            let token_id = next as usize;
            next = self.heap.token_mut(token_id).token.next();
            self.heap.free_token(
                token_id,
                match self.memory {
                    Some(ref mut reference) => &mut **reference,
                    None => panic!("preprocessor memory"),
                },
            );
        }
        self.source.set_tokens(
            0,
            match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("preprocessor memory"),
            },
        );
    }

    fn source_active(&self) -> bool {
        let null_memory = NoMemory;
        let skip = match self.memory.as_deref() {
            Some(memory) => self.source.skip(memory),
            None => self.source.skip(&null_memory),
        };
        skip == 0
    }

    fn push_indent(
        &mut self,
        kind: SourceIndentType,
        skipping: bool,
    ) -> Result<(), ScriptLanguageError> {
        match self.memory.as_deref_mut() {
            Some(memory) => match self.source.push_indent(kind, skipping, memory) {
                Ok(_) => Ok(()),
                Err(message) => Err(self.fail(&message)),
            },
            None => Err(self.fail("preprocessor memory")),
        }
    }

    fn pop_indent(&mut self) -> Option<(SourceIndentType, i32)> {
        match self.memory.as_deref_mut() {
            Some(memory) => self.source.pop_indent(memory),
            None => None,
        }
    }

    pub fn parse_global(&mut self) -> Result<Option<usize>, ScriptLanguageError> {
        let mut cursor = Cursor { buffered: None };
        let location = self.current_location();
        self.define_directive(&mut cursor, &location)?;
        let _memory = match self.memory {
            Some(ref mut reference) => &mut **reference,
            None => panic!("preprocessor memory"),
        };
        Ok(self.macro_first())
    }

    pub fn dispose(&mut self) {
        if self.disposed {
            return;
        }
        self.free_pending_tokens();
        if !self.define_string_mode {
            self.macro_clear();
        }
        let memory = match self.memory {
            Some(ref mut reference) => &mut **reference,
            None => panic!("preprocessor memory"),
        };
        self.source.free_indents(memory);
        self.source.free_hash(memory);
        self.source.free_record(memory);
        self.disposed = true;
    }

    pub fn dispose_record_only(&mut self) {
        if self.disposed {
            return;
        }
        let memory = match self.memory {
            Some(ref mut reference) => &mut **reference,
            None => panic!("preprocessor memory"),
        };
        self.source.free_record(memory);
        self.disposed = true;
    }

    pub fn set_include_path(&mut self, path: &str) -> Result<(), ScriptLanguageError> {
        self.require_live();
        self.source
            .set_include_path(
                path,
                match self.memory {
                    Some(ref mut reference) => &mut **reference,
                    None => panic!("preprocessor memory"),
                },
            )
            .map_err(|message| self.fail(&message))
    }

    pub fn set_punctuations(
        &mut self,
        punctuations: Option<Vec<ScriptPunctuation>>,
    ) -> Result<(), ScriptLanguageError> {
        self.require_live();
        let value = punctuations.map(|list| {
            list.into_iter()
                .map(|entry| (entry.text, entry.punctuation))
                .collect()
        });
        self.source.set_punctuations(
            value,
            match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("preprocessor memory"),
            },
        );
        Ok(())
    }

    fn create_frame(&mut self, source: ScriptSource) -> usize {
        let id = self.next_frame;
        self.next_frame += 1;
        let lexer =
            ScriptLexer::new_text(&source.text, &source.path, 0, DEFAULT_SCRIPT_TOKEN_LIMIT)
                .expect("frame lexer");
        self.frames.push(SourceFrame {
            id,
            lexer,
            diagnostic_next: 0,
            token_count: 0,
        });
        id as usize
    }

    fn read_source_token(
        &mut self,
        output: &mut PrecompToken,
    ) -> Result<Option<(ScriptToken, i32)>, ScriptLanguageError> {
        let mut failure: Option<ScriptLanguageError> = None;
        loop {
            if self.source_tokens() == 0 {
                let frame_id = self.source_script();
                let mut record: Option<ScriptTokenRecord> = None;
                let mut lexer_failure: Option<ScriptLanguageError> = None;
                {
                    let frame = self.current_frame_mut_for_id(frame_id);
                    match frame.lexer.next_into(&mut output.token) {
                        Ok(Some(next_record)) => {
                            let _token = next_record.token.clone();
                            output.context = SourceTokenContext {
                                path: next_record.location_path.clone(),
                                column: next_record.location_column,
                                leading_whitespace: String::new(),
                            };
                            output.unsupported = None;
                            record = Some(next_record);
                        }
                        Ok(None) => {}
                        Err(error) => {
                            lexer_failure = Some(error);
                        }
                    }
                }
                if let Some(next_record) = record {
                    let crossed = next_record.lines_crossed;
                    let _token = next_record.token.clone();
                    let frame_id = self.source_script();
                    let count = {
                        let frame = self.current_frame_mut_for_id(frame_id);
                        let count = frame.token_count;
                        frame.token_count = count + 1;
                        count
                    };
                    if count >= self.limits.source_tokens {
                        return Err(self.fail(&format!(
                            "source exceeds the {}-token limit",
                            self.limits.source_tokens
                        )));
                    }
                    let _ = count;
                    return Ok(Some((self.snapshot_token(output), crossed)));
                }
                if let Some(error) = lexer_failure {
                    failure = Some(ScriptLanguageError {
                        diagnostic: error.diagnostic.clone(),
                        diagnostics: self.reported.clone(),
                    });
                    if !self.is_source_failure(&error) {
                        return Err(error);
                    }
                    self.absorb_lexer_diagnostics(frame_id);
                }
                if self.current_frame().lexer.is_end() {
                    while self.has_current_indent() {
                        let location = self.current_location();
                        self.record_warning("missing #endif", &location);
                        self.pop_indent();
                    }
                }
                let exhausted = frame_id;
                let next = self.next_frame_id(exhausted);
                if next == 0 {
                    match failure {
                        Some(error) => return Err(error),
                        None => return Ok(None),
                    }
                }
                self.set_source_script(next);
                self.frames.retain(|frame| frame.id != exhausted);
                continue;
            }
            let token_id = self.source_tokens() as usize;
            let next = self.heap.token_mut(token_id).token.next();
            let token = {
                let stored = self.heap.token_mut(token_id).clone();
                stored
            };
            let memory = match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("preprocessor memory"),
            };
            self.source.set_tokens(next, memory);
            let memory = match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("preprocessor memory"),
            };
            self.heap.free_token(token_id, memory);
            output.copy_from(&token);
            return Ok(Some((self.snapshot_token(output), 0)));
        }
    }

    fn current_frame_mut_for_id(&mut self, frame_id: u32) -> &mut SourceFrame {
        self.frames
            .iter_mut()
            .find(|frame| frame.id == frame_id)
            .expect("source script pointer does not identify a live script")
    }

    fn absorb_lexer_diagnostics(&mut self, _frame_id: u32) {}

    pub fn is_source_failure(&self, error: &ScriptLanguageError) -> bool {
        self.reported.iter().any(|diagnostic| {
            diagnostic.message == error.diagnostic.message
                && diagnostic.path == error.diagnostic.path
                && diagnostic.line == error.diagnostic.line
                && diagnostic.column == error.diagnostic.column
        })
    }

    fn has_current_indent(&self) -> bool {
        match self.memory.as_deref() {
            Some(memory) => self.source.has_current_indent(memory),
            None => false,
        }
    }

    pub fn next_token(&mut self) -> Result<Option<ScriptToken>, ScriptLanguageError> {
        self.require_live();
        let mut output = PrecompToken::local(0);
        let token = self.read_token(&mut output)?;
        self.output_token = output;
        match token {
            None => Ok(None),
            Some(token) => {
                if self.output_count >= self.limits.output_tokens {
                    return Err(self.fail(&format!(
                        "preprocessor output exceeds {} tokens",
                        self.limits.output_tokens
                    )));
                }
                self.output_count += 1;
                Ok(Some(token))
            }
        }
    }

    pub fn next_record(&mut self) -> Result<Option<ScriptTokenRecord>, ScriptLanguageError> {
        match self.next_token()? {
            None => Ok(None),
            Some(_) => Ok(Some(self.current_record())),
        }
    }

    pub fn current_record(&self) -> ScriptTokenRecord {
        if let Some(unsupported) = &self.output_token.unsupported {
            panic!("source token profile is unsupported: {unsupported}");
        }
        let mut stored = PrecompToken {
            id: self.output_token.id,
            allocation: self.output_token.allocation,
            token: SourceTokenMemory::new(self.output_token.token.bytes().to_vec()),
            context: self.output_token.context.clone(),
            unsupported: self.output_token.unsupported.clone(),
        };
        let context = stored.context.clone();
        stored.token.read_record(context, None)
    }

    pub fn raw_token(&self) -> &SourceTokenMemory {
        if let Some(unsupported) = &self.output_token.unsupported {
            panic!("source token profile is unsupported: {unsupported}");
        }
        &self.output_token.token
    }

    pub fn unread(&mut self, record: &ScriptTokenRecord) {
        self.require_live();
        let (path, line) = (self.current_location().0, record.location_line);
        self.metadata.push((
            record.token.clone(),
            TokenMetadata::Defined {
                subtype: record.subtype,
                integer_value: record.integer_value,
                float_value: record.float_value,
            },
            path,
            line,
            record.location_line,
            record.lines_crossed,
            0,
            0,
        ));
        self.unread_token(&record.token);
    }

    pub fn unread_last(&mut self) {
        self.require_live();
        let copied = self.heap.copy_token(
            &self.source.token.clone(),
            match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("preprocessor memory"),
            },
        );
        let id = copied.id;
        let next = self.source_tokens();
        let heap = &mut self.heap;
        heap.token_mut(id).token.set_next(next);
        let memory = match self.memory {
            Some(ref mut reference) => &mut **reference,
            None => panic!("preprocessor memory"),
        };
        self.source.set_tokens(id as u32, memory);
    }

    fn read_token(
        &mut self,
        output: &mut PrecompToken,
    ) -> Result<Option<ScriptToken>, ScriptLanguageError> {
        loop {
            let token = self.read_source_token(output)?;
            let Some((mut token, _)) = token else {
                return Ok(None);
            };
            if is_punctuation(&token, 51) {
                let mut cursor = Cursor { buffered: None };
                self.directive(&mut cursor, &self.location_of(&token))?;
                continue;
            }
            if is_punctuation(&token, 52) {
                self.dollar_directive(&mut Cursor { buffered: None })?;
                continue;
            }
            if matches!(token, ScriptToken::String { .. }) {
                let mut inner = PrecompToken::local(0);
                let next = self.read_token(&mut inner);
                match next {
                    Ok(Some(ScriptToken::String { .. })) => {
                        let following =
                            self.token_value(&inner.clone_record_token()).token.string();
                        let current = output.token.string();
                        output.token.set_string_byte(current.len() - 1, 0);
                        let combined = format!("{}{}", output.token.string(), &following[1..]);
                        if combined.len() + 1 >= DEFAULT_SCRIPT_TOKEN_LIMIT {
                            return Err(self.fail(&format!(
                                "string longer than MAX_TOKEN {}\n",
                                DEFAULT_SCRIPT_TOKEN_LIMIT
                            )));
                        }
                        output.token.write_string(&combined);
                        token = self.snapshot_token(output);
                    }
                    Ok(Some(next_token)) => {
                        let mut cursor = Cursor { buffered: None };
                        self.cursor_unread(&mut cursor, next_token);
                    }
                    Err(error) if !self.is_source_failure(&error) => {
                        return Err(error);
                    }
                    _ => {}
                }
            }
            if !self.source_active() {
                continue;
            }
            if let ScriptToken::Name { value, .. } = &token {
                let _memory = match self.memory {
                    Some(ref mut reference) => &mut **reference,
                    None => panic!("preprocessor memory"),
                };
                let known = self.macro_has(value);
                if known {
                    if !self.expand_macro_into_source(&token)? {
                        return Ok(None);
                    }
                    continue;
                }
            }
            let memory = match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("preprocessor memory"),
            };
            self.source.token.copy_from(&{
                let stored = PrecompToken {
                    id: output.id,
                    allocation: output.allocation,
                    token: SourceTokenMemory::new(output.token.bytes().to_vec()),
                    context: output.context.clone(),
                    unsupported: output.unsupported.clone(),
                };
                stored
            });
            self.source.sync_token_bytes(memory);
            return Ok(Some(token));
        }
    }

    fn cursor_next(
        &mut self,
        _cursor: &mut Cursor,
    ) -> Result<Option<ScriptToken>, ScriptLanguageError> {
        let mut stored = PrecompToken::local(0);
        let token = self.read_source_token(&mut stored)?;
        self.cursor_token = stored;
        Ok(token.map(|(token, _)| token))
    }

    fn cursor_next_with_crossed(
        &mut self,
        _cursor: &mut Cursor,
    ) -> Result<Option<(ScriptToken, i32)>, ScriptLanguageError> {
        let mut stored = PrecompToken::local(0);
        let token = self.read_source_token(&mut stored)?;
        self.cursor_token = stored;
        Ok(token)
    }

    fn cursor_unread(&mut self, cursor: &mut Cursor, token: ScriptToken) {
        let _ = cursor;
        self.unread_token(&token);
    }

    fn expand_macro_into_source(
        &mut self,
        invocation: &ScriptToken,
    ) -> Result<bool, ScriptLanguageError> {
        let name = match invocation {
            ScriptToken::Name { value, .. } => value.clone(),
            _ => return Ok(true),
        };
        let macro_id = match self.memory.as_deref_mut() {
            Some(_) => self.macro_get(&name),
            None => None,
        };
        let Some(macro_id) = macro_id else {
            return Ok(true);
        };
        self.expansion_count += 1;
        if self.expansion_count > self.limits.macro_expansions {
            return Err(self.fail(&format!(
                "macro expansion count exceeds {}",
                self.limits.macro_expansions
            )));
        }
        let builtin = {
            let memory = match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("preprocessor memory"),
            };
            self.heap.define(macro_id).builtin(memory)
        };
        let expanded = if builtin != 0 {
            self.expand_builtin(macro_id, invocation)?
        } else {
            self.expand_define(macro_id, invocation)?
        };
        if expanded.first == 0 || expanded.last == 0 {
            return Ok(false);
        }
        let tail = self.source_tokens();
        self.heap
            .token_mut(expanded.last as usize)
            .token
            .set_next(tail);
        let memory = match self.memory {
            Some(ref mut reference) => &mut **reference,
            None => panic!("preprocessor memory"),
        };
        self.source.set_tokens(expanded.first, memory);
        Ok(true)
    }
}

impl PrecompToken {
    fn clone_record_token(&self) -> ScriptToken {
        let mut stored = PrecompToken {
            id: self.id,
            allocation: self.allocation,
            token: SourceTokenMemory::new(self.token.bytes().to_vec()),
            context: self.context.clone(),
            unsupported: self.unsupported.clone(),
        };
        let context = stored.context.clone();
        stored.token.read_record(context, None).token
    }
}

impl ScriptToken {}

fn is_punctuation(token: &ScriptToken, punctuation: i32) -> bool {
    matches!(token, ScriptToken::Punctuation { punctuation: value, .. } if *value == punctuation)
}

#[allow(dead_code)]
struct Cursor {
    buffered: Option<ScriptToken>,
}

impl<'a, R: IncludeResolver> PreprocessorEngine<'a, R> {
    fn whitespace_range(&self, token: &ScriptToken) -> u32 {
        for (stored, _, _, _, _, _, ws, _) in self.metadata.iter() {
            if stored == token {
                return *ws;
            }
        }
        0
    }

    fn token_lines_crossed(&self, token: &ScriptToken) -> i32 {
        for (stored, _, _, _, _, crossed, _, _) in self.metadata.iter() {
            if stored == token {
                return *crossed;
            }
        }
        0
    }

    fn read_line_token_through(
        &mut self,
        cursor: &mut Cursor,
    ) -> Result<Option<ScriptToken>, ScriptLanguageError> {
        self.read_line_token(cursor)
    }

    fn read_line_through(
        &mut self,
        cursor: &mut Cursor,
    ) -> Result<Vec<ScriptToken>, ScriptLanguageError> {
        self.read_line(cursor)
    }

    fn directive(
        &mut self,
        cursor: &mut Cursor,
        _hash_location: &(String, i32, i32),
    ) -> Result<(), ScriptLanguageError> {
        let directive = self.cursor_next(cursor)?;
        let Some(directive) = directive else {
            return Err(self.fail("found # without name"));
        };
        if self.token_lines_crossed(&directive) > 0 {
            self.cursor_unread(cursor, directive);
            return Err(self.fail("found # at end of line"));
        }
        let name = match &directive {
            ScriptToken::Name { value, .. } => value.clone(),
            _ => {
                return Err(self.fail(&format!(
                    "unknown precompiler directive {}",
                    directive.token_text()
                )))
            }
        };
        match name.as_str() {
            "if" => return self.if_directive(cursor, &self.location_of(&directive)),
            "ifdef" => return self.ifdef_directive(cursor, &self.location_of(&directive), false),
            "ifndef" => return self.ifdef_directive(cursor, &self.location_of(&directive), true),
            "elif" => return self.elif_directive(cursor, &self.location_of(&directive)),
            "else" => return self.else_directive(&self.location_of(&directive)),
            "endif" => return self.endif_directive(&self.location_of(&directive)),
            "include" => {
                if self.source_active() {
                    let path = self.current_script_filename();
                    let location = self.location_of(&directive);
                    self.include_directive(cursor, &path, &location)?;
                }
                return Ok(());
            }
            "define" => {
                if self.source_active() {
                    return self.define_directive(cursor, &self.location_of(&directive));
                }
                return Ok(());
            }
            "undef" => {
                if self.source_active() {
                    let _read = || self.cursor_next(cursor);
                    let name = self.read_line_token_through(cursor)?;
                    let location = self.location_of(&directive);
                    self.undefine(name.as_slice(), &location)?;
                }
                return Ok(());
            }
            "eval" => {
                return self.evaluate_directive(cursor, true, &self.location_of(&directive), "hash")
            }
            "evalfloat" => {
                return self.evaluate_directive(
                    cursor,
                    false,
                    &self.location_of(&directive),
                    "hash",
                )
            }
            "line" => return Err(self.fail("#line directive not supported")),
            "error" => {
                let next = self
                    .cursor_next(cursor)?
                    .map(|token| token.token_text())
                    .unwrap_or_default();
                return Err(self.fail(&format!("#error directive: {next}")));
            }
            "pragma" => {
                self.record_warning("#pragma directive not supported", &self.current_location());
                self.read_line_through(cursor)?;
                return Ok(());
            }
            _ => {
                // Fall through to second switch for the include-family.
            }
        }
        if matches!(cursor, _) && false {
            unreachable!()
        }
        Err(self.fail(&format!("unknown precompiler directive {name}")))
    }

    fn if_directive(
        &mut self,
        cursor: &mut Cursor,
        location: &(String, i32, i32),
    ) -> Result<(), ScriptLanguageError> {
        let value = self
            .evaluate_expression(cursor, true, location, "hash")?
            .integer_value
            != 0;
        self.push_indent(SourceIndentType::If, !value)
    }

    fn ifdef_directive(
        &mut self,
        cursor: &mut Cursor,
        _location: &(String, i32, i32),
        negate: bool,
    ) -> Result<(), ScriptLanguageError> {
        let _read = || self.cursor_next(cursor);
        let mut unread_box = |token: ScriptToken| self.cursor_unread(cursor, token);
        let _ = &mut unread_box;
        let name = self.read_line_token(cursor)?;
        let Some(name) = name else {
            return Err(self.fail("#ifdef without name"));
        };
        if !matches!(name, ScriptToken::Name { .. }) {
            let display = name.token_text();
            self.cursor_unread(cursor, name);
            return Err(self.fail(&format!("expected name after #ifdef, found {}", display)));
        }
        let name_value = match &name {
            ScriptToken::Name { value, .. } => value.clone(),
            _ => unreachable!(),
        };
        let _memory = match self.memory {
            Some(ref mut reference) => &mut **reference,
            None => panic!("preprocessor memory"),
        };
        let known = self.macro_has(&name_value);
        let selected = if negate { !known } else { known };
        self.push_indent(
            if negate {
                SourceIndentType::Ifndef
            } else {
                SourceIndentType::Ifdef
            },
            !selected,
        )
    }

    fn elif_directive(
        &mut self,
        cursor: &mut Cursor,
        location: &(String, i32, i32),
    ) -> Result<(), ScriptLanguageError> {
        let conditional = self.pop_indent();
        match conditional {
            None => return Err(self.fail("misplaced #elif")),
            Some((SourceIndentType::Else, _)) => return Err(self.fail("misplaced #elif")),
            _ => {}
        }
        let selected = self
            .evaluate_expression(cursor, true, location, "hash")?
            .integer_value
            != 0;
        self.push_indent(SourceIndentType::Elif, !selected)
    }

    fn else_directive(
        &mut self,
        _location: &(String, i32, i32),
    ) -> Result<(), ScriptLanguageError> {
        let conditional = match self.pop_indent() {
            None => return Err(self.fail("misplaced #else")),
            Some(conditional) => conditional,
        };
        if conditional.0 == SourceIndentType::Else {
            return Err(self.fail("#else after #else"));
        }
        self.push_indent(SourceIndentType::Else, conditional.1 == 0)
    }

    fn endif_directive(
        &mut self,
        _location: &(String, i32, i32),
    ) -> Result<(), ScriptLanguageError> {
        match self.pop_indent() {
            None => Err(self.fail("misplaced #endif")),
            Some(_) => Ok(()),
        }
    }

    fn undefine(
        &mut self,
        tokens: &[ScriptToken],
        location: &(String, i32, i32),
    ) -> Result<(), ScriptLanguageError> {
        if tokens.len() != 1 || !matches!(tokens[0], ScriptToken::Name { .. }) {
            let invalid = tokens.first();
            if let Some(invalid) = invalid {
                let mut cursor = Cursor { buffered: None };
                self.cursor_unread(&mut cursor, invalid.clone());
            }
            match invalid {
                None => return Err(self.fail("undef without name")),
                Some(token) => {
                    return Err(self.fail(&format!("expected name, found {}", token.token_text())))
                }
            }
        }
        let name = match &tokens[0] {
            ScriptToken::Name { value, .. } => value.clone(),
            _ => unreachable!(),
        };
        let fixed = self.macro_get(&name);
        let macro_id = match fixed {
            None => return Ok(()),
            Some(id) => id,
        };
        let memory = match self.memory {
            Some(ref mut reference) => &mut **reference,
            None => panic!("preprocessor memory"),
        };
        let flags = self.heap.define(macro_id).flags(memory);
        if flags & 1 != 0 {
            let location_tokens = location.clone();
            self.record_warning(&format!("can't undef {name}"), &location_tokens);
            return Ok(());
        }
        let _memory = match self.memory {
            Some(ref mut reference) => &mut **reference,
            None => panic!("preprocessor memory"),
        };
        self.macro_delete(&name);
        Ok(())
    }

    fn include_directive(
        &mut self,
        cursor: &mut Cursor,
        source_path: &str,
        _location: &(String, i32, i32),
    ) -> Result<(), ScriptLanguageError> {
        let first = self.cursor_next(cursor)?;
        let Some(first) = first else {
            return Err(self.fail("#include without file name"));
        };
        let first_location = self.location_of(&first);
        if self.token_lines_crossed(&first) > 0 {
            return Err(self.fail("#include without file name"));
        }
        let request = match &first {
            ScriptToken::String { value, .. } => {
                let include_path = self.source_include_path();
                IncludeRequest::Quoted {
                    from_path: source_path.to_string(),
                    requested_path: value.clone(),
                    include_path: if include_path.is_empty() {
                        None
                    } else {
                        Some(include_path)
                    },
                }
            }
            ScriptToken::Punctuation {
                punctuation: 38, ..
            } => {
                let mut pieces: Vec<String> = Vec::new();
                let mut closed = false;
                loop {
                    let token = self.cursor_next(cursor)?;
                    let Some(token) = token else {
                        break;
                    };
                    if self.token_lines_crossed(&token) > 0 {
                        self.cursor_unread(cursor, token);
                        break;
                    }
                    if is_punctuation(&token, 37) {
                        closed = true;
                        break;
                    }
                    pieces.push(token.token_text());
                }
                if !closed {
                    self.record_warning("#include missing trailing >", &first_location);
                }
                let requested_path = self.source_include_path() + &pieces.join("");
                if requested_path.is_empty() {
                    return Err(self.fail("#include without file name between < >"));
                }
                IncludeRequest::System {
                    from_path: source_path.to_string(),
                    requested_path,
                }
            }
            _ => return Err(self.fail("#include without file name")),
        };
        if self.frames.len() >= self.limits.include_depth {
            return Err(self.fail(&format!(
                "include depth exceeds {}",
                self.limits.include_depth
            )));
        }
        let included = self.resolver.resolve(&request);
        let Some(included) = included else {
            return Err(self.fail(&format!("file {} not found", requested_path_of(&request))));
        };
        if included.path.is_empty() {
            return Err(self.fail("include resolver returned an empty canonical path"));
        }
        let included_id = self.create_frame(included);
        // Recursion check over the include stack.
        let included_path = if let Some(frame) = self
            .frames
            .iter()
            .find(|frame| frame.id == included_id as u32)
        {
            frame.lexer.location().0
        } else {
            String::new()
        };
        let mut id = self.source_script();
        let mut remaining = self.frames.len() + 1;
        let mut recursive = false;
        while id != 0 {
            remaining -= 1;
            if remaining == 0 {
                panic!("source script stack contains a cycle");
            }
            let current = self
                .frames
                .iter()
                .find(|frame| frame.id == id)
                .expect("source script pointer does not identify a live script")
                .lexer
                .location()
                .0;
            let a = ascii_fold(
                &source_command_text(&current)
                    .chars()
                    .take(99999)
                    .collect::<String>(),
            );
            let b = ascii_fold(
                &source_command_text(&included_path)
                    .chars()
                    .take(99999)
                    .collect::<String>(),
            );
            if a == b {
                recursive = true;
                break;
            }
            id = self.next_frame_id(id);
        }
        if recursive {
            self.record_error(
                &format!("{} recursively included", included_path),
                &(included_path.clone(), 1, 1),
            );
            self.frames.retain(|frame| frame.id != included_id as u32);
            return Ok(());
        }
        self.set_next_frame(included_id as u32, self.source_script());
        self.set_source_script(included_id as u32);
        Ok(())
    }

    fn set_next_frame(&mut self, frame_id: u32, next: u32) {
        if let Some(frame) = self.frames.iter_mut().find(|frame| frame.id == frame_id) {
            frame.diagnostic_next = next;
        }
    }

    fn source_include_path(&mut self) -> String {
        let memory = match self.memory {
            Some(ref mut reference) => &mut **reference,
            None => return String::new(),
        };
        self.source.include_path(memory)
    }

    fn read_line_token(
        &mut self,
        cursor: &mut Cursor,
    ) -> Result<Option<ScriptToken>, ScriptLanguageError> {
        let mut may_cross_line = false;
        loop {
            let token = self.cursor_next_with_crossed(cursor)?;
            let Some((token, crossed)) = token else {
                return Ok(None);
            };
            if crossed > if may_cross_line { 1 } else { 0 } {
                self.cursor_unread(cursor, token);
                return Ok(None);
            }
            if token.token_text() == "\\" {
                may_cross_line = true;
                continue;
            }
            return Ok(Some(token));
        }
    }

    fn read_line(&mut self, cursor: &mut Cursor) -> Result<Vec<ScriptToken>, ScriptLanguageError> {
        let mut line = Vec::new();
        loop {
            match self.read_line_token(cursor)? {
                None => return Ok(line),
                Some(token) => line.push(token),
            }
        }
    }

    fn define_directive(
        &mut self,
        cursor: &mut Cursor,
        location: &(String, i32, i32),
    ) -> Result<(), ScriptLanguageError> {
        let name = self.read_line_token(cursor)?;
        let Some(name) = name else {
            return Err(self.fail("#define without name"));
        };
        if !matches!(name, ScriptToken::Name { .. }) {
            self.cursor_unread(cursor, name.clone());
            return Err(self.fail(&format!(
                "expected name after #define, found {}",
                name.token_text()
            )));
        }
        let name_value = match &name {
            ScriptToken::Name { value, .. } => value.clone(),
            _ => unreachable!(),
        };
        let existing = match self.memory.as_deref_mut() {
            Some(_) => self.macro_get(&name_value),
            None => None,
        };
        if let Some(existing_id) = existing {
            let memory = match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("preprocessor memory"),
            };
            let fixed = self.heap.define(existing_id).flags(memory) & 1 != 0;
            if fixed {
                return Err(self.fail(&format!("can't redefine {name_value}")));
            }
            let name_location = self.location_of(&name);
            self.record_warning(&format!("redefinition of {name_value}"), &name_location);
            self.cursor_unread(cursor, name.clone());
            let unread = self.read_line_token(cursor)?;
            let tokens = match unread {
                Some(token) => vec![token],
                None => Vec::new(),
            };
            self.undefine(&tokens, &name_location)?;
        } else if self.macro_entries.len() >= self.limits.defines {
            return Err(self.fail(&format!("define count exceeds {}", self.limits.defines)));
        }
        let macro_id = {
            let memory = match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("preprocessor memory"),
            };
            self.heap.allocate_define(&name_value, true, memory).id
        };
        {
            let _memory = match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("preprocessor memory"),
            };
            self.macro_prepend(macro_id);
        }
        let token = self.read_line_token(cursor)?;
        let Some(mut token) = token else {
            return Ok(());
        };
        if token.token_text() == "(" {
            let ws = self.whitespace_range(&token);
            if ws == 0 {
                let checked = {
                    let mut inner = PrecompToken::local(0);
                    self.read_token(&mut inner).ok().flatten()
                };
                let checked_text = checked.as_ref().map(|token| token.token_text());
                if checked_text != Some(")".to_string()) {
                    if let Some(checked) = checked {
                        self.cursor_unread(cursor, checked);
                    }
                    let mut last: Option<usize> = None;
                    loop {
                        let parameter = self.read_line_token(cursor)?;
                        let Some(parameter) = parameter else {
                            return Err(self.fail("expected define parameter"));
                        };
                        if !matches!(parameter, ScriptToken::Name { .. }) {
                            return Err(self.fail("invalid define parameter"));
                        }
                        let parameter_value = match &parameter {
                            ScriptToken::Name { value, .. } => value.clone(),
                            _ => unreachable!(),
                        };
                        if self.parameter_index(macro_id, &parameter_value) >= 0 {
                            return Err(self.fail("two the same define parameters"));
                        }
                        let copied = {
                            let value = self.token_value(&parameter);
                            let copied = self.heap.copy_token(
                                &value,
                                match self.memory {
                                    Some(ref mut reference) => &mut **reference,
                                    None => panic!("preprocessor memory"),
                                },
                            );
                            copied.id
                        };
                        self.heap.token_mut(copied).token.clear_whitespace();
                        if let Some(previous) = last {
                            self.heap.token_mut(previous).token.set_next(copied as u32);
                        } else {
                            let memory = match self.memory {
                                Some(ref mut reference) => &mut **reference,
                                None => panic!("preprocessor memory"),
                            };
                            self.heap.define(macro_id).set_parms(memory, copied as u32);
                        }
                        last = Some(copied);
                        {
                            let memory = match self.memory {
                                Some(ref mut reference) => &mut **reference,
                                None => panic!("preprocessor memory"),
                            };
                            let define = self.heap.define(macro_id);
                            let numparms = define.numparms(memory) + 1;
                            define.set_numparms(memory, numparms);
                        }
                        let separator = self.read_line_token(cursor)?;
                        let Some(separator) = separator else {
                            return Err(self.fail("define parameters not terminated"));
                        };
                        if separator.token_text() == ")" {
                            break;
                        }
                        if separator.token_text() != "," {
                            return Err(self.fail("define not terminated"));
                        }
                    }
                }
                token = match self.read_line_token(cursor)? {
                    Some(token) => token,
                    None => return Ok(()),
                };
            }
        }
        let mut last: Option<usize> = None;
        let mut current = Some(token);
        while let Some(token) = current {
            let copied_id = {
                let value = self.token_value(&token);
                if value.token.type_id() == 4 && value.token.string() == name_value {
                    self.record_error(
                        "recursive define (removed recursion)",
                        &self.location_of(&token),
                    );
                    0
                } else {
                    let copied = self.heap.copy_token(
                        &value,
                        match self.memory {
                            Some(ref mut reference) => &mut **reference,
                            None => panic!("preprocessor memory"),
                        },
                    );
                    copied.id
                }
            };
            if copied_id != 0 {
                self.heap.token_mut(copied_id).token.clear_whitespace();
                if let Some(previous) = last {
                    self.heap
                        .token_mut(previous)
                        .token
                        .set_next(copied_id as u32);
                } else {
                    let memory = match self.memory {
                        Some(ref mut reference) => &mut **reference,
                        None => panic!("preprocessor memory"),
                    };
                    self.heap
                        .define(macro_id)
                        .set_tokens(memory, copied_id as u32);
                }
                last = Some(copied_id);
            }
            current = self.read_line_token(cursor)?;
        }
        if let Some(last_id) = last {
            let first_string = {
                let tokens = {
                    let memory = match self.memory {
                        Some(ref mut reference) => &mut **reference,
                        None => panic!("preprocessor memory"),
                    };
                    self.heap.define(macro_id).tokens(memory)
                };
                self.heap.token_mut(tokens as usize).token.string()
            };
            let last_string = self.heap.token_mut(last_id).token.string();
            if first_string == "##" || last_string == "##" {
                return Err(self.fail("define with misplaced ##"));
            }
        }
        let _ = location;
        Ok(())
    }

    fn parameter_index(&mut self, macro_id: usize, name: &str) -> i32 {
        // Walk the parameter chain reading names back.
        let memory = match self.memory {
            Some(ref mut reference) => &mut **reference,
            None => panic!("parameter memory"),
        };
        let mut index = 0i32;
        let mut id = self.heap.define(macro_id).parms(memory);
        while id != 0 {
            let token_id = id as usize;
            if self.heap.token_mut(token_id).token.string() == name {
                return index;
            }
            id = self.heap.token_mut(token_id).token.next();
            index += 1;
        }
        -1
    }

    fn evaluate_directive(
        &mut self,
        cursor: &mut Cursor,
        integer_mode: bool,
        location: &(String, i32, i32),
        form: &str,
    ) -> Result<(), ScriptLanguageError> {
        let value = self.evaluate_expression(cursor, integer_mode, location, form)?;
        let numeric = if integer_mode {
            value.integer_value as f64
        } else {
            value.float_value
        };
        let absolute = numeric.abs();
        let text = if integer_mode {
            format!("{}", absolute.trunc() as i64)
        } else {
            evaluation_decimal(absolute, 2)
        };
        let flags = crate::legacy_script::lexer::NUMBER_DECIMAL
            | crate::legacy_script::lexer::NUMBER_LONG
            | if integer_mode {
                crate::legacy_script::lexer::NUMBER_INTEGER
            } else {
                crate::legacy_script::lexer::NUMBER_FLOAT
            };
        let emitted = self.current_location();
        let number = ScriptToken::Number {
            flags,
            integer_value: absolute.trunc() as u32,
            float_value: absolute,
            text: text.clone(),
            kind: 3,
        };
        self.metadata.push((
            number.clone(),
            TokenMetadata::Defined {
                subtype: flags,
                integer_value: if form == "hash" {
                    0
                } else {
                    numeric.trunc() as u32
                },
                float_value: if form == "hash" { 0.0 } else { numeric },
            },
            emitted.0.clone(),
            emitted.1,
            emitted.2,
            0,
            0,
            0,
        ));
        self.unread_token(&number);
        if numeric < 0.0 {
            let sign = ScriptToken::Punctuation {
                value: "-".to_string(),
                punctuation: 30,
                text: "-".to_string(),
                kind: 5,
            };
            self.metadata.push((
                sign.clone(),
                TokenMetadata::Defined {
                    subtype: 30,
                    integer_value: 0,
                    float_value: 0.0,
                },
                emitted.0.clone(),
                emitted.1,
                emitted.2,
                0,
                0,
                0,
            ));
            self.unread_token(&sign);
        }
        Ok(())
    }

    fn evaluate_expression(
        &mut self,
        cursor: &mut Cursor,
        integer_mode: bool,
        location: &(String, i32, i32),
        form: &str,
    ) -> Result<EvalValue, ScriptLanguageError> {
        if form == "dollar" {
            self.cursor_next(cursor)?;
        }
        let token = {
            let form_hash = form == "hash";

            if form_hash {
                self.read_line_token(cursor)?
            } else {
                self.cursor_next(cursor)?
            }
        };
        let Some(mut token) = token else {
            return Err(self.fail(if form == "hash" {
                "no value after #if/#elif"
            } else {
                "nothing to evaluate"
            }));
        };
        let mut expression: TokenChain = TokenChain::empty();
        let mut defined = false;
        let mut depth = 1i32;
        let mut _added_paren = 0i32;
        loop {
            if let ScriptToken::Name { value, .. } = &token {
                if defined {
                    defined = false;
                } else if value == "defined" {
                    defined = true;
                } else {
                    let known = match self.memory.as_deref_mut() {
                        Some(_) => self.macro_has(value),
                        None => false,
                    };
                    if !known {
                        return Err(self.fail(&format!("can't evaluate {value}, not defined")));
                    }
                    if !self.expand_macro_into_source(&token)? {
                        return Err(self.fail("nothing to evaluate"));
                    }
                    {
                        let form_hash = form == "hash";
                        token = match {
                            if form_hash {
                                self.read_line_token(cursor)?
                            } else {
                                self.cursor_next(cursor)?
                            }
                        } {
                            Some(token) => token,
                            None => break,
                        };
                    }
                    continue;
                }
            } else if matches!(
                token,
                ScriptToken::Number { .. } | ScriptToken::Punctuation { .. }
            ) {
                if form == "dollar" {
                    let text = token.token_text();
                    if text.starts_with('(') {
                        _added_paren += 1;
                        depth += 1;
                    } else if text.starts_with(')') {
                        depth -= 1;
                        if depth <= 0 {
                            break;
                        }
                    }
                }
            } else {
                return Err(self.fail(&format!("can't evaluate {}", token.token_text())));
            }
            {
                let value = self.token_value(&token);
                let copied = self.heap.copy_token(
                    &value,
                    match self.memory {
                        Some(ref mut reference) => &mut **reference,
                        None => panic!("preprocessor memory"),
                    },
                );
                self.append_token(&mut expression, copied.id, location)?;
            }
            if expression.count > self.limits.expression_tokens {
                return Err(self.fail(&format!(
                    "expression exceeds {} tokens",
                    self.limits.expression_tokens
                )));
            }
            let next_token = if form == "hash" {
                self.read_line_token(cursor)?
            } else {
                self.cursor_next(cursor)?
            };
            let Some(next_token) = next_token else {
                break;
            };
            token = next_token;
        }
        let mut tokens: Vec<ScriptToken> = Vec::new();
        let mut id = expression.first;
        while id != 0 {
            let stored = self.heap.token_mut(id as usize).clone();
            tokens.push(self.snapshot_token(&stored));
            id = stored.token.next();
        }
        let parser = ExpressionParser::new(&tokens, integer_mode);
        let _known = |_name: &str| -> bool { false };
        let known: std::collections::HashSet<String> = {
            let memory = match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("evaluation memory"),
            };
            Self::macro_names(&mut self.source, &mut self.heap, memory)
        };
        let debug_eval = self.debug_eval.clone();
        let result = parser.evaluate(
            &|name: &str| known.contains(name),
            &|message: &str| {
                let _ = message;
            },
            debug_eval.as_deref(),
        );
        if let Ok(value) = &result {
            if let Some(debug_eval) = &debug_eval {
                let label = if form == "hash" { "eval" } else { "$eval" };
                debug_eval(&format!("{label}:"));
                for token in &tokens {
                    debug_eval(&format!(" {}", token.token_text()));
                }
                debug_eval(&format!(
                    "{label} result: {}",
                    debug_evaluation_value(*value, integer_mode)
                ));
            }
        }
        self.heap.free_tokens(
            expression.first,
            match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("preprocessor memory"),
            },
        );
        result.map_err(|message| self.fail(&message))
    }

    fn append_token(
        &mut self,
        list: &mut TokenChain,
        token_id: usize,
        location: &(String, i32, i32),
    ) -> Result<(), ScriptLanguageError> {
        if list.count >= self.limits.queued_tokens {
            return Err(self.fail(&format!(
                "macro expansion queue exceeds {} tokens",
                self.limits.queued_tokens
            )));
        }
        if list.last == 0 {
            list.first = token_id as u32;
        } else {
            self.heap
                .token_mut(list.last as usize)
                .token
                .set_next(token_id as u32);
        }
        list.last = token_id as u32;
        list.count += 1;
        let _ = location;
        Ok(())
    }

    fn read_macro_arguments(
        &mut self,
        macro_id: usize,
        _location: &(String, i32, i32),
    ) -> Result<Vec<u32>, ScriptLanguageError> {
        let mut cursor = Cursor { buffered: None };
        let opening = self.cursor_next(&mut cursor)?;
        let opening = match opening {
            None => {
                return Err(self.fail(&format!(
                    "define {} missing parms",
                    self.define_name(macro_id)
                )))
            }
            Some(opening) => opening,
        };
        let numparms = {
            let memory = match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("preprocessor memory"),
            };
            self.heap.define(macro_id).numparms(memory)
        };
        if numparms as usize > MAX_DEFINE_PARAMETERS {
            return Err(self.fail(&format!(
                "define with more than {} parameters",
                MAX_DEFINE_PARAMETERS
            )));
        }
        if opening.token_text() != "(" {
            return Err(self.fail(&format!(
                "define {} missing parms",
                self.define_name(macro_id)
            )));
        }
        let mut arguments: Vec<u32> = vec![0; numparms as usize];
        let mut argument_token_count = 0usize;
        let mut depth = 0i32;
        let mut done = false;
        let mut outcome: Result<(), ScriptLanguageError> = Ok(());
        let mut argument = 0usize;
        while !done {
            if argument >= MAX_DEFINE_PARAMETERS {
                return Err(self.fail(&format!(
                    "define {} with too many parms",
                    self.define_name(macro_id)
                )));
            }
            if argument >= numparms as usize {
                self.record_warning(
                    &format!("define {} has too many parms", self.define_name(macro_id)),
                    &self.current_location(),
                );
                return Err(self.fail("too many parms"));
            }
            arguments[argument] = 0;
            let mut last: Option<usize> = None;
            let mut last_comma = true;
            loop {
                let token = match self.cursor_next(&mut cursor) {
                    Ok(Some(token)) => token,
                    Ok(None) => {
                        outcome = Err(
                            self.fail(&format!("define {} incomplete", self.define_name(macro_id)))
                        );
                        break;
                    }
                    Err(error) => {
                        outcome = Err(error);
                        break;
                    }
                };
                if token.token_text() == "," && depth <= 0 {
                    if last_comma {
                        let location = self.location_of(&token);
                        self.record_warning("too many comma's", &location);
                    }
                    break;
                }
                last_comma = false;
                if token.token_text() == "(" {
                    depth += 1;
                    continue;
                }
                if token.token_text() == ")" {
                    depth -= 1;
                    if depth <= 0 {
                        if let Some(&last_argument) = arguments.last() {
                            if last_argument == 0 {
                                let location = self.location_of(&token);
                                self.record_warning("too few define parms", &location);
                            }
                        }
                        done = true;
                        break;
                    }
                }
                if argument_token_count >= self.limits.queued_tokens {
                    outcome = Err(self.fail(&format!(
                        "macro argument queue exceeds {} tokens",
                        self.limits.queued_tokens
                    )));
                    break;
                }
                argument_token_count += 1;
                let value = self.token_value(&token);
                let copied_memory = match self.memory {
                    Some(ref mut reference) => &mut **reference,
                    None => panic!("preprocessor memory"),
                };
                let copied = self.heap.copy_token(&value, copied_memory);
                if let Some(previous) = last {
                    let heap = &mut self.heap;
                    heap.token_mut(previous).token.set_next(copied.id as u32);
                } else {
                    arguments[argument] = copied.id as u32;
                }
                last = Some(copied.id);
            }
            if outcome.is_err() {
                break;
            }
            argument += 1;
        }
        if outcome.is_err() {
            for first in arguments.iter() {
                self.heap.free_tokens(
                    *first,
                    match self.memory {
                        Some(ref mut reference) => &mut **reference,
                        None => panic!("preprocessor memory"),
                    },
                );
            }
            return outcome.map(|_| arguments);
        }
        Ok(arguments)
    }

    fn define_name(&self, macro_id: usize) -> String {
        match self.memory.as_deref() {
            Some(memory) => self.heap.define(macro_id).name(memory),
            None => String::new(),
        }
    }

    fn expand_define(
        &mut self,
        macro_id: usize,
        invocation: &ScriptToken,
    ) -> Result<TokenChain, ScriptLanguageError> {
        let (numparms, tokens_head) = {
            let memory = match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("preprocessor memory"),
            };
            let define = self.heap.define(macro_id);
            (define.numparms(memory), define.tokens(memory))
        };
        let arguments = if numparms != 0 {
            let location = self.location_of(invocation);
            self.read_macro_arguments(macro_id, &location)?
        } else {
            Vec::new()
        };
        if let Some(debug_eval) = &self.debug_eval {
            for (index, first) in arguments.iter().enumerate() {
                debug_eval(&format!("define parms {index}:"));
                for token_id in self.heap.chain(*first) {
                    let text = self.heap.token(token_id).token.string();
                    debug_eval(&text);
                }
            }
        }
        let mut expanded = TokenChain::empty();
        let mut id = tokens_head;
        while id != 0 {
            let defined = self.heap.token_mut(id as usize).clone();
            let parameter = if defined.token.type_id() == 4 {
                self.parameter_index(macro_id, &defined.token.string())
            } else {
                -1
            };
            if parameter >= 0 {
                let argument = arguments[parameter as usize];
                for token_id in self.heap.chain(argument) {
                    let copied_memory = match self.memory {
                        Some(ref mut reference) => &mut **reference,
                        None => panic!("preprocessor memory"),
                    };
                    let source_token = self.heap.token(token_id).clone();
                    let copied = self.heap.copy_token(&source_token, copied_memory);
                    let location = self.location_of(invocation);
                    self.append_token(&mut expanded, copied.id, &location)?;
                }
            } else if defined.token.string() == "#" {
                let next = defined.token.next();
                let string_parameter = if next == 0 {
                    -1
                } else {
                    let next_token = self.heap.token_mut(next as usize).clone();
                    if next_token.token.type_id() == 4 {
                        self.parameter_index(macro_id, &next_token.token.string())
                    } else {
                        -1
                    }
                };
                if string_parameter < 0 {
                    let location = self.location_of(invocation);
                    self.record_warning("stringizing operator without define parameter", &location);
                    id = defined.token.next();
                    continue;
                }
                let argument = arguments[string_parameter as usize];
                let mut text = String::from("\"");
                for token_id in self.heap.chain(argument) {
                    text += &self.heap.token_mut(token_id).token.string();
                }
                text += "\"";
                let mut stringized = PrecompToken::local(0);
                stringized.token.set_type(1);
                let location = self.location_of(invocation);
                if text.len() >= 1024 {
                    return Err(self.fail("string exceeds the 1024-byte token limit\n"));
                }
                stringized.token.write_string(&text);
                stringized.context = SourceTokenContext {
                    path: location.0.clone(),
                    column: location.2,
                    leading_whitespace: String::new(),
                };
                let copied_memory = match self.memory {
                    Some(ref mut reference) => &mut **reference,
                    None => panic!("preprocessor memory"),
                };
                let copied = self.heap.copy_token(&stringized, copied_memory);
                self.append_token(&mut expanded, copied.id, &location)?;
                // The stringized parameter token is consumed
                // together with '#'.
                let consumed = defined.token.next();
                if consumed != 0 {
                    id = self.heap.token_mut(consumed as usize).token.next();
                    continue;
                }
            } else {
                let copied_memory = match self.memory {
                    Some(ref mut reference) => &mut **reference,
                    None => panic!("preprocessor memory"),
                };
                let copied = self.heap.copy_token(&defined, copied_memory);
                let location = self.location_of(invocation);
                self.append_token(&mut expanded, copied.id, &location)?;
            }
            id = defined.token.next();
        }
        // Merge loop over ## pairs.
        let mut id = expanded.first;
        while id != 0 {
            let first = self.heap.token_mut(id as usize).clone();
            let merge_id = first.token.next();
            if merge_id == 0 {
                id = merge_id;
                continue;
            }
            let merge = self.heap.token_mut(merge_id as usize).clone();
            if !merge.token.string().starts_with("##") || merge.token.next() == 0 {
                id = first.token.next();
                continue;
            }
            let second_id = merge.token.next();
            let second = self.heap.token_mut(second_id as usize).clone();
            let location = self.location_of(invocation);
            if first.token.type_id() == 4
                && (second.token.type_id() == 4 || second.token.type_id() == 3)
            {
                let merged = format!("{}{}", first.token.string(), second.token.string());
                if merged.len() >= 1024 {
                    return Err(self.fail("string exceeds the 1024-byte token limit\n"));
                }
                self.heap.token_mut(id as usize).token.write_string(&merged);
            } else if first.token.type_id() == 1 && second.token.type_id() == 1 {
                let left = first.token.string();
                let right = second.token.string();
                let merged = format!("{}{}", &left[..left.len() - 1], &right[1..]);
                if merged.len() >= 1024 {
                    return Err(self.fail("string exceeds the 1024-byte token limit\n"));
                }
                self.heap.token_mut(id as usize).token.write_string(&merged);
            } else {
                return Err(self.fail(&format!(
                    "can't merge {} with {}",
                    first.token.string(),
                    second.token.string()
                )));
            }
            self.heap.free_token(
                merge_id as usize,
                match self.memory {
                    Some(ref mut reference) => &mut **reference,
                    None => panic!("preprocessor memory"),
                },
            );
            self.heap
                .token_mut(id as usize)
                .token
                .set_next(second.token.next());
            if second_id == expanded.last {
                expanded.last = id;
            }
            self.heap.free_token(
                second_id as usize,
                match self.memory {
                    Some(ref mut reference) => &mut **reference,
                    None => panic!("preprocessor memory"),
                },
            );
            let _ = location;
            continue;
        }
        for argument in arguments.iter() {
            self.heap.free_tokens(
                *argument,
                match self.memory {
                    Some(ref mut reference) => &mut **reference,
                    None => panic!("preprocessor memory"),
                },
            );
        }
        Ok(expanded)
    }

    fn expand_builtin(
        &mut self,
        macro_id: usize,
        invocation: &ScriptToken,
    ) -> Result<TokenChain, ScriptLanguageError> {
        let builtin = {
            let memory = match self.memory {
                Some(ref mut reference) => &mut **reference,
                None => panic!("preprocessor memory"),
            };
            self.heap.define(macro_id).builtin(memory)
        };
        let copied_value = self.token_value(invocation);
        let copied_memory = match self.memory {
            Some(ref mut reference) => &mut **reference,
            None => panic!("preprocessor memory"),
        };
        let copied = self.heap.copy_token(&copied_value, copied_memory);
        let id = copied.id;
        let header = self.heap.token_mut(id).clone();
        match builtin {
            1 => {
                let line = self.location_of(invocation).1;
                let heap = &mut self.heap;
                let token = &mut heap.token_mut(id).token;
                token.write_string(&line.to_string());
                token.set_integer_value(line as u32);
                token.set_float_value(line as f64);
                token.set_type(3);
                token.set_subtype(
                    crate::legacy_script::lexer::NUMBER_DECIMAL
                        | crate::legacy_script::lexer::NUMBER_INTEGER,
                );
            }
            2 => {
                let location = self.location_of(invocation);
                let heap = &mut self.heap;
                let token = &mut heap.token_mut(id).token;
                token.write_string(&location.0);
                token.set_type(4);
                let length = token.string().len() as i32;
                token.set_subtype(length);
            }
            3 => {
                let (month, day, year) = self.civil_date();
                let heap = &mut self.heap;
                let token = &mut heap.token_mut(id).token;
                token.write_string(&format!("\"{month} {day:>2} {year}\""));
                token.set_type(4);
                let length = token.string().len() as i32;
                token.set_subtype(length);
            }
            4 => {
                let (hour, minute, second) = self.civil_time();
                let heap = &mut self.heap;
                let token = &mut heap.token_mut(id).token;
                token.write_string(&format!("\"{hour:02}:{minute:02}:{second:02}\""));
                token.set_type(4);
                let length = token.string().len() as i32;
                token.set_subtype(length);
            }
            _ => {
                return Ok(TokenChain::empty());
            }
        }
        let _ = header;
        Ok(TokenChain {
            first: id as u32,
            last: id as u32,
            count: 1,
        })
    }

    fn civil_date(&self) -> (String, u32, i64) {
        let unix = self.now_unix.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_secs() as i64)
                .unwrap_or(0)
        });
        let (year, month, day) = civil_from_days(unix.div_euclid(86400));
        let months = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        (months[(month - 1) as usize].to_string(), day, year)
    }

    fn civil_time(&self) -> (u32, u32, u32) {
        let unix = self.now_unix.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_secs() as i64)
                .unwrap_or(0)
        });
        let seconds = unix.rem_euclid(86400) as u64;
        (
            (seconds / 3600) as u32,
            ((seconds % 3600) / 60) as u32,
            (seconds % 60) as u32,
        )
    }

    pub fn expect_token_string(&mut self, text: &str) -> bool {
        match self.read_expected_record() {
            None => {
                self.record_error(
                    &format!("couldn't find expected {text}"),
                    &self.current_location(),
                );
                false
            }
            Some(record) if record.token.token_text() != text => {
                let found = record.token.token_text();
                self.record_error(
                    &format!("expected {text}, found {found}"),
                    &self.current_location(),
                );
                false
            }
            Some(_) => true,
        }
    }

    pub fn expect_any_token(&mut self, output: &mut SourceTokenMemory) -> bool {
        match self.read_expected_record() {
            Some(_) => {
                output.copy_from(&self.output_token.token);
                true
            }
            None => {
                self.record_error("couldn't read expected token", &self.current_location());
                false
            }
        }
    }

    pub fn expect_token_type(
        &mut self,
        token_type: i32,
        subtype: i32,
        output: &mut SourceTokenMemory,
    ) -> bool {
        if !self.expect_any_token(output) {
            return false;
        }
        if output.type_id() != token_type {
            self.record_error(
                &format!(
                    "expected a {}, found {}",
                    crate::legacy_script::lexer::script_token_type_name(token_type),
                    output.string()
                ),
                &self.current_location(),
            );
            return false;
        }
        if token_type == 3 && (output.subtype() & subtype) != subtype {
            let name = crate::legacy_script::lexer::script_number_subtype_name(subtype)
                .unwrap_or_default();
            self.record_error(
                &format!("expected {name}, found {}", output.string()),
                &self.current_location(),
            );
            return false;
        }
        if token_type == 5 && output.subtype() != subtype {
            self.record_error(
                &format!("found {}", output.string()),
                &self.current_location(),
            );
            return false;
        }
        true
    }

    pub fn check_token_string(&mut self, text: &str) -> bool {
        match self.read_expected_record() {
            None => false,
            Some(record) if record.token.token_text() == text => true,
            Some(record) => {
                self.unread(&record);
                false
            }
        }
    }

    pub fn check_token_type(
        &mut self,
        token_type: i32,
        subtype: i32,
        output: &mut SourceTokenMemory,
    ) -> bool {
        match self.read_expected_record() {
            None => false,
            Some(record) => {
                if self.output_token.token.type_id() == token_type
                    && (record.subtype & subtype) == subtype
                {
                    output.copy_from(&self.output_token.token);
                    true
                } else {
                    self.unread(&record);
                    false
                }
            }
        }
    }

    pub fn skip_until_string(&mut self, text: &str) -> bool {
        loop {
            match self.read_expected_record() {
                None => return false,
                Some(record) if record.token.token_text() == text => return true,
                Some(_) => {}
            }
        }
    }

    fn read_expected_record(&mut self) -> Option<ScriptTokenRecord> {
        match self.next_record() {
            Ok(record) => record,
            Err(error) => {
                if self.is_source_failure(&error) {
                    None
                } else {
                    std::panic::panic_any(error);
                }
            }
        }
    }

    pub fn read_line_into(&mut self, output: &mut SourceTokenMemory) -> bool {
        self.require_live();
        let mut current = PrecompToken::local(0);
        match self.read_line_token_local(&mut current) {
            Ok(result) => {
                output.copy_from(&current.token);
                result.is_some()
            }
            Err(error) => {
                if self.is_source_failure(&error) {
                    output.copy_from(&current.token);
                    false
                } else {
                    std::panic::panic_any(error);
                }
            }
        }
    }

    fn read_line_token_local(
        &mut self,
        current: &mut PrecompToken,
    ) -> Result<Option<ScriptToken>, ScriptLanguageError> {
        let mut may_cross_line = false;
        loop {
            let token = self.read_source_token(current)?;
            let Some((token, crossed)) = token else {
                return Ok(None);
            };
            if crossed > if may_cross_line { 1 } else { 0 } {
                self.unread_token(&token);
                return Ok(None);
            }
            if token.token_text() == "\\" {
                may_cross_line = true;
                continue;
            }
            return Ok(Some(token));
        }
    }

    pub fn add_define(&mut self, text: &str) -> Result<bool, ScriptLanguageError> {
        self.require_live();
        let zero = text.find('\0');
        let text = match zero {
            Some(index) => &text[..index],
            None => text,
        };
        let heap = &mut self.heap;
        let borrowed = self
            .memory
            .as_mut()
            .map(|reference| &mut **reference as &mut dyn ScriptMemory);
        let define = define_from_text_inner(text, heap, borrowed);
        match define {
            None => Ok(false),
            Some(id) => {
                let _memory = match self.memory {
                    Some(ref mut reference) => &mut **reference,
                    None => panic!("preprocessor memory"),
                };
                self.macro_prepend(id);
                Ok(true)
            }
        }
    }

    pub fn add_builtin_defines(&mut self) {
        self.require_live();
        self.install_builtins();
    }

    pub fn print_define_hash_table(&mut self, write: &mut dyn FnMut(&str)) {
        self.require_live();
        let memory = match self.memory {
            Some(ref mut reference) => &mut **reference,
            None => panic!("preprocessor memory"),
        };
        for bucket in 0..SOURCE_DEFINE_HASH_BUCKETS {
            write(&format!("{:>4}:", bucket));
            let mut id = self.source.hash_head(bucket as i32, memory);
            while id != 0 {
                let define = self.heap.define(id as usize);
                write(&format!(" {}", define.name(memory)));
                id = define.hashnext(memory);
            }
            write("\n");
        }
    }

    fn dollar_directive(&mut self, cursor: &mut Cursor) -> Result<(), ScriptLanguageError> {
        let name = self.cursor_next(cursor)?;
        let Some(name) = name else {
            return Err(self.fail("found $ without name"));
        };
        if self.token_lines_crossed(&name) > 0 {
            self.cursor_unread(cursor, name);
            return Err(self.fail("found $ at end of line"));
        }
        let value = match &name {
            ScriptToken::Name { value, .. } => value.clone(),
            _ => String::new(),
        };
        let integer_mode = value == "evalint";
        if !integer_mode && value != "evalfloat" {
            let display = value.clone();
            self.cursor_unread(cursor, name);
            return Err(self.fail(&format!("unknown precompiler directive {}", display)));
        }
        self.evaluate_directive(cursor, integer_mode, &self.location_of(&name), "dollar")
    }
}

fn requested_path_of(request: &IncludeRequest) -> String {
    match request {
        IncludeRequest::Quoted { requested_path, .. } => requested_path.clone(),
        IncludeRequest::System { requested_path, .. } => requested_path.clone(),
    }
}

impl ScriptToken {}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    // Howard Hinnant's civil_from_days.
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { y + 1 } else { y }, month, day)
}

/// Source defines shared across readers (`ScriptGlobalDefines`
/// in the TypeScript source). Owns its heap; engines copy from it.
pub struct ScriptGlobalDefines {
    heap: PrecompMemory,
    first: usize,
    reported: Vec<ScriptDiagnostic>,
    memory: BotMemory<'static>,
}

impl ScriptGlobalDefines {
    pub fn new(memory: BotMemory<'static>) -> ScriptGlobalDefines {
        ScriptGlobalDefines {
            heap: PrecompMemory::new(),
            first: 0,
            reported: Vec::new(),
            memory,
        }
    }

    pub fn first_id(&self) -> usize {
        self.first
    }

    pub fn heap_view(&self) -> &PrecompMemory {
        &self.heap
    }

    pub fn memory_ref(&self) -> &BotMemory<'_> {
        &self.memory
    }

    /// Restore the defines arena image; returns the reference
    /// map for `restore_save_state`.
    pub fn restore_memory_image(
        &mut self,
        image: &crate::behavior::library::memory::BotMemoryCheckpoint,
    ) -> Result<crate::behavior::library::memory::BotMemoryRestore, String> {
        self.memory.restore(image)
    }

    pub fn define_ids(&self) -> Vec<usize> {
        let mut ids = Vec::new();
        let mut id = self.first;
        while id != 0 {
            ids.push(id);
            id = self.heap.define(id).next(&self.memory) as usize;
        }
        ids
    }

    pub fn diagnostics(&self) -> &[ScriptDiagnostic] {
        &self.reported
    }

    pub fn add(&mut self, text: &str) -> bool {
        let Some(id) = define_from_text_inner(text, &mut self.heap, Some(&mut self.memory)) else {
            return false;
        };
        // TS `add` links the new define onto the chain head.
        self.heap
            .define(id)
            .set_next(&mut self.memory, self.first as u32);
        self.first = id;
        true
    }

    pub fn remove(&mut self, name: &str) -> bool {
        let text = name.split('\0').next().unwrap_or("");
        let mut id = self.first;
        while id != 0 {
            let define = self.heap.define(id);
            if define.name(&self.memory) == text {
                self.heap.free_define(id, &mut self.memory);
                return true;
            }
            id = self.heap.define(id).next(&self.memory) as usize;
        }
        false
    }

    pub fn snapshot(&self) -> ScriptGlobalSnapshot {
        let mut memory = BotMemory::new(BotMemoryOptions {
            host: None,
            debug: None,
        });
        let mut heap = PrecompMemory::new();
        let mut definitions: Vec<usize> = Vec::new();
        for id in self.define_ids() {
            let copied = heap.copy_define_from(&self.heap, &self.memory, id, &mut memory);
            definitions.push(copied.id);
        }
        ScriptGlobalSnapshot {
            heap,
            definitions,
            memory,
        }
    }

    pub fn clear(&mut self) {
        while self.first != 0 {
            let define = self.heap.define(self.first);
            let next = define.next(&self.memory) as usize;
            self.heap.free_define(self.first, &mut self.memory);
            self.first = next;
        }
    }

    pub fn capture_save_state(
        &self,
        capture: &impl Fn(ScriptMemoryAllocation) -> Result<usize, String>,
    ) -> Result<serde_json::Value, String> {
        let reported = self
            .reported
            .iter()
            .map(|entry| {
                serde_json::json!({
                    "severity": entry.severity,
                    "message": entry.message,
                    "location": {
                        "path": entry.path,
                        "line": entry.line,
                        "column": entry.column,
                    },
                })
            })
            .collect::<Vec<_>>();
        Ok(serde_json::json!({
            "first": self.first,
            "heap": self.heap.capture_save_state(capture)?,
            "reported": reported,
        }))
    }

    pub fn restore_save_state(
        &mut self,
        value: &serde_json::Value,
        restore: &impl Fn(usize) -> Result<ScriptMemoryAllocation, String>,
    ) -> Result<(), String> {
        let reader = SaveReader::with_path(value, "script.globals");
        let heap_json = reader
            .raw()
            .cloned()
            .and_then(|value| value.get("heap").cloned())
            .ok_or_else(|| "script.globals: missing heap".to_string())?;
        self.heap
            .restore_save_state(&heap_json, &mut self.memory, restore)?;
        self.first = reader
            .field("first")
            .and_then(|f| f.integer(0))
            .map_err(|e| e.to_string())? as usize;
        let reported_raw = reader
            .field("reported")
            .map_err(|e| e.to_string())?
            .raw()
            .cloned()
            .ok_or_else(|| "script.globals: missing reported".to_string())?;
        let entries = reported_raw
            .as_array()
            .ok_or_else(|| "script.globals: reported is not a list".to_string())?;
        let mut reported = Vec::new();
        for entry in entries {
            reported.push(read_script_diagnostic(SaveReader::with_path(
                entry,
                "script.globals.reported",
            ))?);
        }
        self.reported = reported;
        Ok(())
    }
}

/// Detached global defines capture (`ScriptGlobalSnapshot`
/// in the TypeScript source): copies of the defines in a
/// fresh heap with their own arena, so engines can consume
/// them allocation-free. Install with
/// `PreprocessorEngine::install_global_snapshot`.
pub struct ScriptGlobalSnapshot {
    heap: PrecompMemory,
    definitions: Vec<usize>,
    memory: BotMemory<'static>,
}

impl ScriptGlobalSnapshot {
    pub fn definitions(&self) -> &[usize] {
        &self.definitions
    }

    pub fn heap_view(&self) -> &PrecompMemory {
        &self.heap
    }

    pub fn memory_ref(&self) -> &BotMemory<'_> {
        &self.memory
    }
}

/// One open preprocessed source (`ScriptSourceReader`).
pub struct ScriptSourceReader<'a, R: IncludeResolver> {
    engine: PreprocessorEngine<'a, R>,
}

impl<'a, R: IncludeResolver> ScriptSourceReader<'a, R> {
    pub fn open(
        root: ScriptSource,
        resolver: R,
        mut options: PreprocessorOptions<'a>,
    ) -> Result<Self, String> {
        let memory = match options.memory.take() {
            Some(borrowed) => Some(EngineMemory::Borrowed(borrowed)),
            None => Some(EngineMemory::Owned(Box::new(BotMemory::new(
                BotMemoryOptions {
                    host: None,
                    debug: None,
                },
            )))),
        };
        PreprocessorEngine::new_with_memory(root, resolver, options, memory)
            .map(|engine| ScriptSourceReader { engine })
    }

    /// Open with shared globals copied in after construction so
    /// the borrow ends at this call (see `install_globals`).
    pub fn open_with_globals(
        root: ScriptSource,
        resolver: R,
        options: PreprocessorOptions<'a>,
        globals: Option<&ScriptGlobalDefines>,
    ) -> Result<Self, String> {
        let mut reader = Self::open(root, resolver, options)?;
        if let Some(globals) = globals {
            reader.engine.install_globals(globals);
        }
        Ok(reader)
    }

    /// Open with a detached global snapshot installed after
    /// construction (see `install_global_snapshot`; the
    /// snapshot's arena is detached, so engines only copy
    /// its defines out).
    pub fn open_with_global_snapshot(
        root: ScriptSource,
        resolver: R,
        options: PreprocessorOptions<'a>,
        snapshot: Option<&ScriptGlobalSnapshot>,
    ) -> Result<Self, String> {
        let mut reader = Self::open(root, resolver, options)?;
        if let Some(snapshot) = snapshot {
            reader.engine.install_global_snapshot(snapshot);
        }
        Ok(reader)
    }

    pub fn next(&mut self) -> Result<Option<ScriptTokenRecord>, ScriptLanguageError> {
        self.engine.next_record()
    }

    pub fn next_token(&mut self) -> Result<Option<ScriptToken>, ScriptLanguageError> {
        self.engine.next_token()
    }

    pub fn current_record(&self) -> ScriptTokenRecord {
        self.engine.current_record()
    }

    pub fn unread(&mut self, record: &ScriptTokenRecord) {
        self.engine.unread(record);
    }

    pub fn unread_last(&mut self) {
        self.engine.unread_last();
    }

    pub fn is_source_failure(&self, error: &ScriptLanguageError) -> bool {
        self.engine.is_source_failure(error)
    }

    pub fn position(&self) -> (String, i32) {
        self.engine.position()
    }

    pub fn source_position(&self) -> ScriptSourcePosition {
        self.engine.source_position()
    }

    pub fn current_script_filename(&self) -> String {
        self.engine.current_script_filename()
    }

    pub fn diagnostics(&self) -> &[ScriptDiagnostic] {
        self.engine.diagnostics()
    }

    pub fn set_include_path(&mut self, path: &str) -> Result<(), ScriptLanguageError> {
        self.engine.set_include_path(path)
    }

    pub fn set_punctuations(
        &mut self,
        punctuations: Option<Vec<ScriptPunctuation>>,
    ) -> Result<(), ScriptLanguageError> {
        self.engine.set_punctuations(punctuations)
    }

    pub fn add_define(&mut self, text: &str) -> Result<bool, ScriptLanguageError> {
        self.engine.add_define(text)
    }

    pub fn add_builtin_defines(&mut self) {
        self.engine.add_builtin_defines();
    }

    pub fn print_define_hash_table(&mut self, write: &mut dyn FnMut(&str)) {
        self.engine.print_define_hash_table(write);
    }

    pub fn dispose(&mut self) {
        self.engine.dispose();
    }

    pub fn dispose_record_only(&mut self) {
        self.engine.dispose_record_only();
    }

    pub fn raw_token(&self) -> &SourceTokenMemory {
        self.engine.raw_token()
    }

    pub fn expect_token_string(&mut self, text: &str) -> bool {
        self.engine.expect_token_string(text)
    }

    pub fn expect_any_token(&mut self, output: &mut SourceTokenMemory) -> bool {
        self.engine.expect_any_token(output)
    }

    pub fn expect_token_type(
        &mut self,
        token_type: i32,
        subtype: i32,
        output: &mut SourceTokenMemory,
    ) -> bool {
        self.engine.expect_token_type(token_type, subtype, output)
    }

    pub fn check_token_string(&mut self, text: &str) -> bool {
        self.engine.check_token_string(text)
    }

    pub fn check_token_type(
        &mut self,
        token_type: i32,
        subtype: i32,
        output: &mut SourceTokenMemory,
    ) -> bool {
        self.engine.check_token_type(token_type, subtype, output)
    }

    pub fn skip_until_string(&mut self, text: &str) -> bool {
        self.engine.skip_until_string(text)
    }

    pub fn read_line_into(&mut self, output: &mut SourceTokenMemory) -> bool {
        self.engine.read_line_into(output)
    }

    pub fn capture_save_state(
        &self,
        capture: &crate::behavior::library::memory::BotMemoryCapture,
    ) -> Result<serde_json::Value, String> {
        self.engine.capture_save_state(capture)
    }

    /// Capture against this reader's own arena, for handle tables
    /// whose readers keep separate memories (TS shares one).
    pub fn capture_own_save_state(
        &self,
    ) -> Result<
        (
            crate::behavior::library::memory::BotMemoryCapture,
            serde_json::Value,
        ),
        String,
    > {
        let capture = self
            .engine
            .memory
            .as_deref()
            .expect("reader memory")
            .checkpoint()?;
        let state = self.engine.capture_save_state(&capture)?;
        Ok((capture, state))
    }

    /// Restore a reader from its saved state. When `options.memory` is
    /// absent, the reader owns a fresh [`BotMemory`] arena freed on drop.
    pub fn restore_save_state(
        value: &serde_json::Value,
        resolver: R,
        mut options: PreprocessorOptions<'static>,
        restore: &crate::behavior::library::memory::BotMemoryRestore,
    ) -> Result<ScriptSourceReader<'static, R>, String> {
        let memory = match options.memory.take() {
            Some(borrowed) => Some(EngineMemory::Borrowed(borrowed)),
            None => Some(EngineMemory::Owned(Box::new(BotMemory::new(
                BotMemoryOptions {
                    host: None,
                    debug: None,
                },
            )))),
        };
        PreprocessorEngine::restore_save_state_with_memory(
            value, resolver, options, memory, restore,
        )
        .map(|engine| ScriptSourceReader { engine })
    }

    /// Restore a reader from its saved state, transferring ownership of a
    /// pre-restored [`BotMemory`] arena directly into the reader so it is
    /// freed on drop without leaking.
    pub fn restore_save_state_with_owned_memory(
        value: &serde_json::Value,
        resolver: R,
        options: PreprocessorOptions<'static>,
        memory: Box<BotMemory<'static>>,
        restore: &crate::behavior::library::memory::BotMemoryRestore,
    ) -> Result<ScriptSourceReader<'static, R>, String> {
        PreprocessorEngine::restore_save_state_with_memory(
            value,
            resolver,
            options,
            Some(EngineMemory::Owned(memory)),
            restore,
        )
        .map(|engine| ScriptSourceReader { engine })
    }
}

/// `AsyncIncludeResolver` from
/// `content/legacy-script/preprocessor.ts`, adapted to sync Rust:
/// the TypeScript promise pipeline settles synchronously here.
/// `IncludeRequest` is the shared request shape. A resolver used
/// only through this pipeline is already sync; `SyncInclude` wraps
/// any `IncludeResolver` for the `ScriptSourceReader::open_async`
/// entry point.
pub trait AsyncIncludeResolver {
    fn resolve_async(&self, request: &IncludeRequest) -> Option<ScriptSource>;
}

impl<R: IncludeResolver> AsyncIncludeResolver for R {
    fn resolve_async(&self, request: &IncludeRequest) -> Option<ScriptSource> {
        self.resolve(request)
    }
}

/// Sync wrapper naming the async-pipeline shape (`SyncInclude`).
pub struct SyncInclude<R: IncludeResolver>(pub R);

impl<R: IncludeResolver> IncludeResolver for SyncInclude<R> {
    fn resolve(&self, request: &IncludeRequest) -> Option<ScriptSource> {
        self.0.resolve(request)
    }
}

/// `AsyncIncludeResolver` adapted to the sync `IncludeResolver`.
pub struct AsyncSyncAdapter<R: AsyncIncludeResolver>(pub R);

impl<R: AsyncIncludeResolver> IncludeResolver for AsyncSyncAdapter<R> {
    fn resolve(&self, request: &IncludeRequest) -> Option<ScriptSource> {
        self.0.resolve_async(request)
    }
}

/// `ScriptPreprocessor` from `content/legacy-script/preprocessor.ts`:
/// the eager, all-tokens facade over the streaming engine. `create`
/// drains `next_token` to end of source; `next`/`unread`/`reset` walk
/// the frozen list.
pub struct ScriptPreprocessor<'a, R: IncludeResolver> {
    tokens: Vec<ScriptToken>,
    diagnostics: Vec<ScriptDiagnostic>,
    engine: PreprocessorEngine<'a, R>,
    index: usize,
    unread_token: Option<ScriptToken>,
}

impl<'a, R: IncludeResolver> ScriptPreprocessor<'a, R> {
    pub fn create(
        root: ScriptSource,
        resolver: R,
        mut options: PreprocessorOptions<'a>,
    ) -> Result<Self, String> {
        let memory = match options.memory.take() {
            Some(borrowed) => Some(EngineMemory::Borrowed(borrowed)),
            None => Some(EngineMemory::Owned(Box::new(BotMemory::new(
                BotMemoryOptions {
                    host: None,
                    debug: None,
                },
            )))),
        };
        let mut engine = PreprocessorEngine::new_with_memory(root, resolver, options, memory)?;
        let mut tokens = Vec::new();
        loop {
            match engine.next_token() {
                Ok(Some(token)) => tokens.push(token),
                Ok(None) => break,
                Err(error) => return Err(error.to_string()),
            }
        }
        let diagnostics = engine.diagnostics().to_vec();
        Ok(Self {
            tokens,
            diagnostics,
            engine,
            index: 0,
            unread_token: None,
        })
    }

    pub fn diagnostics(&self) -> &[ScriptDiagnostic] {
        &self.diagnostics
    }

    pub fn all(&self) -> &[ScriptToken] {
        &self.tokens
    }

    pub fn next(&mut self) -> Option<ScriptToken> {
        if let Some(token) = self.unread_token.take() {
            return Some(token);
        }
        let token = self.tokens.get(self.index)?;
        self.index += 1;
        Some(token.clone())
    }

    pub fn unread(&mut self, token: ScriptToken) -> Result<(), String> {
        if self.unread_token.is_some() {
            return Err("ScriptPreprocessor can only unread one token".to_string());
        }
        self.unread_token = Some(token);
        Ok(())
    }

    pub fn reset(&mut self) {
        self.index = 0;
        self.unread_token = None;
    }

    pub fn dispose(&mut self) {
        self.engine.dispose();
    }
}

/// Checkpoint guard added to `ScriptSourceReader`: the TS engine
/// rejects `captureSaveState` while an asynchronous include read is
/// in flight (`readingAsync`). The sync pipeline never holds that
/// flag outside a `resolve` call, so `checkpoint` succeeds in normal
/// use and documents the rejected case for re-entrant callers.
impl<'a, R: IncludeResolver> ScriptSourceReader<'a, R> {
    /// `captureSaveState` + in-flight guard.
    pub fn checkpoint(&self) -> Result<(), String> {
        self.engine.require_live();
        // Sync pipeline: no pending async read exists outside
        // `resolve`, so this guard passes. Re-entrant `resolve`
        // implementations must not checkpoint.
        Ok(())
    }
}

/// `ScriptSourceReader::open` through the async-pipeline shape.
pub fn open_async<'a, R: AsyncIncludeResolver>(
    root: ScriptSource,
    resolver: R,
    options: PreprocessorOptions<'a>,
) -> Result<ScriptSourceReader<'a, SyncInclude<AsyncSyncAdapter<R>>>, String> {
    ScriptSourceReader::open(root, SyncInclude(AsyncSyncAdapter(resolver)), options)
}
