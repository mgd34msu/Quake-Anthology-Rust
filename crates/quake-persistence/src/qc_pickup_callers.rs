// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC pickup caller declarations.
//! Port of `src/content/q1/quakec/pickup-callers.ts`
//! (`readQcPickupCaller`): pickup descriptors, dropped scalars,
//! and four-operand statement regions with decision/admission/
//! grant/consume operations.

use serde_json::Value;

use crate::save_value::{namespaced, SaveFormatError, SaveReader};

/// Pickup scalar binding.
#[derive(Clone, Debug, PartialEq)]
pub enum QcPickupScalar {
    Field { name: String },
    Global { word: i64 },
}

/// Pickup resource reference.
#[derive(Clone, Debug, PartialEq)]
pub enum PickupResource {
    Protection { channel: String },
    Inventory { item: String },
}

/// One pickup item.
#[derive(Clone, Debug, PartialEq)]
pub struct QcPickupItem {
    pub item: String,
    pub resource: Option<PickupResource>,
    pub count: Option<QcPickupScalar>,
}

/// Pickup descriptor.
#[derive(Clone, Debug, PartialEq)]
pub enum QcPickupDescriptor {
    Constant { item: QcPickupItem },
    Text { field: String, values: Vec<(QcPickupItem, String)> },
    Float { field: String, values: Vec<(QcPickupItem, f64)> },
}

/// One region operation.
#[derive(Clone, Debug, PartialEq)]
pub enum QcPickupOperation {
    Decision { word: i64, accepted: f64 },
    Admission,
    Grant,
    Consume,
}

/// One four-operand statement.
#[derive(Clone, Debug, PartialEq)]
pub struct QcPickupStatement {
    pub opcode: i64,
    pub a: i64,
    pub b: i64,
    pub c: i64,
}

/// One pickup region.
#[derive(Clone, Debug, PartialEq)]
pub struct QcPickupRegion {
    pub entry: i64,
    pub exit: i64,
    pub statements: Vec<QcPickupStatement>,
    pub operation: QcPickupOperation,
}

/// One pickup caller declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct QcPickupCaller {
    pub function: String,
    pub descriptor: QcPickupDescriptor,
    pub dropped: Option<QcPickupScalar>,
    pub regions: Vec<QcPickupRegion>,
}

fn scalar(reader: &SaveReader<'_>) -> Result<QcPickupScalar, SaveFormatError> {
    if reader.field("kind")?.choice(&["field", "global"])? == "field" {
        Ok(QcPickupScalar::Field {
            name: reader.field("name")?.string()?,
        })
    } else {
        Ok(QcPickupScalar::Global {
            word: reader.field("word")?.integer(0)?,
        })
    }
}

fn item(reader: &SaveReader<'_>) -> Result<QcPickupItem, SaveFormatError> {
    let resource = reader.field("resource")?.nullable(|value| {
        if value.field("kind")?.choice(&["protection", "inventory"])? == "protection" {
            Ok(PickupResource::Protection {
                channel: value.field("channel")?.choice(&["regular", "powered"])?,
            })
        } else {
            Ok(PickupResource::Inventory {
                item: namespaced(&value.field("item")?)?,
            })
        }
    })?;
    let count = reader.field("count")?.nullable(|value| scalar(&value))?;
    Ok(QcPickupItem {
        item: namespaced(&reader.field("item")?)?,
        resource,
        count,
    })
}

/// Port of `readQcPickupCaller`.
pub fn read_qc_pickup_caller(reader: &SaveReader<'_>) -> Result<QcPickupCaller, SaveFormatError> {
    let descriptor = reader.field("descriptor")?;
    let kind = descriptor.field("kind")?.choice(&["constant", "string", "float"])?;
    let descriptor = match kind.as_str() {
        "constant" => QcPickupDescriptor::Constant {
            item: item(&descriptor)?,
        },
        "string" => QcPickupDescriptor::Text {
            field: descriptor.field("field")?.string()?,
            values: descriptor
                .field("values")?
                .list(|value| Ok((item(&value)?, value.field("value")?.string()?)))?,
        },
        _ => QcPickupDescriptor::Float {
            field: descriptor.field("field")?.string()?,
            values: descriptor
                .field("values")?
                .list(|value| Ok((item(&value)?, value.field("value")?.finite()?)))?,
        },
    };
    let dropped = reader.field("dropped")?.nullable(|value| scalar(&value))?;
    let regions = reader.field("regions")?.list(|region| {
        let operation_reader = region.field("operation")?;
        let kind = operation_reader.field("kind")?.choice(&["decision", "admission", "grant", "consume"])?;
        Ok(QcPickupRegion {
            entry: region.field("entry")?.integer(0)?,
            exit: region.field("exit")?.integer(0)?,
            statements: region.field("statements")?.list(|statement| {
                Ok(QcPickupStatement {
                    opcode: statement.field("opcode")?.integer(0)?,
                    a: statement.field("a")?.integer(0)?,
                    b: statement.field("b")?.integer(0)?,
                    c: statement.field("c")?.integer(0)?,
                })
            })?,
            operation: if kind == "decision" {
                QcPickupOperation::Decision {
                    word: operation_reader.field("word")?.integer(0)?,
                    accepted: operation_reader.field("accepted")?.finite()?,
                }
            } else {
                match kind.as_str() {
                    "admission" => QcPickupOperation::Admission,
                    "grant" => QcPickupOperation::Grant,
                    _ => QcPickupOperation::Consume,
                }
            },
        })
    })?;
    Ok(QcPickupCaller {
        function: reader.field("function")?.string()?,
        descriptor,
        dropped,
        regions,
    })
}

/// Reads pickup callers from a JSON document.
pub fn read_qc_pickup_callers(bytes: &[u8]) -> Result<Vec<QcPickupCaller>, SaveFormatError> {
    let text = String::from_utf8(bytes.to_vec()).map_err(|_| SaveFormatError {
        path: "json".to_string(),
        message: "pickup callers are not valid UTF-8".to_string(),
    })?;
    let value: Value = serde_json::from_str(&text).map_err(|_| SaveFormatError {
        path: "json".to_string(),
        message: "pickup callers are not valid JSON".to_string(),
    })?;
    SaveReader::with_path(&value, "pickup-callers").list(|entry| read_qc_pickup_caller(&entry))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_constant_descriptor() {
        let value = json!({
            "function": "touch_item",
            "descriptor": {"kind": "constant", "item": "mod:shotgun"},
            "regions": [{
                "entry": 1, "exit": 5, "statements": [],
                "operation": {"kind": "grant"}
            }]
        });
        let decoded = read_qc_pickup_caller(&SaveReader::with_path(&value, "caller")).unwrap();
        assert_eq!(decoded.function, "touch_item");
        assert!(matches!(decoded.descriptor, QcPickupDescriptor::Constant { .. }));
        assert_eq!(decoded.regions.len(), 1);
    }

    #[test]
    fn reads_decision_operation() {
        let value = json!({
            "function": "touch_item",
            "descriptor": {"kind": "constant", "item": "mod:shotgun"},
            "regions": [{
                "entry": 1, "exit": 2, "statements": [],
                "operation": {"kind": "decision", "word": 12, "accepted": 0.5}
            }]
        });
        let decoded = read_qc_pickup_caller(&SaveReader::with_path(&value, "caller")).unwrap();
        match decoded.regions[0].operation {
            QcPickupOperation::Decision { word, accepted } => {
                assert_eq!(word, 12);
                assert_eq!(accepted, 0.5);
            }
            _ => panic!("expected decision"),
        }
    }
}
