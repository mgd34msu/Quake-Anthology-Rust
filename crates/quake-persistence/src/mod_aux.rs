// SPDX-License-Identifier: GPL-2.0-or-later
//! Small mod declaration readers.
//! Port of `src/content/mods/client-input.ts` (`readModClientInput`),
//! `src/content/mods/client-outputs.ts` (`readClientOutputDeclarations`)
//! and `src/content/mods/pickups.ts` (`readModPickupRule`).

use crate::save_value::{namespaced, SaveFormatError, SaveReader};

/// One client input binding.
#[derive(Clone, Debug, PartialEq)]
pub struct ModClientInput<Call, Output> {
    pub scope: String,
    pub phase: String,
    pub calls: Vec<Call>,
    pub outputs: Option<Vec<Output>>,
}

/// Read client input bindings. Outputs require a declared before source adapter.
pub fn read_mod_client_input<Call, Output>(
    reader: &SaveReader<'_>,
    read_call: impl Fn(&SaveReader<'_>) -> Result<Call, SaveFormatError>,
    read_output: Option<impl Fn(&SaveReader<'_>) -> Result<Output, SaveFormatError>>,
) -> Result<Vec<ModClientInput<Call, Output>>, SaveFormatError> {
    reader.list(|entry| {
        let scope = entry.field("scope")?.choice(&["client-command", "movement-slice"])?;
        let phase = entry.field("phase")?.choice(&["before", "after"])?;
        let calls = entry
            .field("calls")?
            .list(|value| read_call(&value))?;
        if entry.field("outputs")?.raw().is_none() {
            return Ok(ModClientInput {
                scope,
                phase,
                calls,
                outputs: None,
            });
        }
        let read_output = match &read_output {
            Some(read_output) if phase == "before" => read_output,
            _ => {
                return Err(crate::save_value::SaveFormatError {
                    path: String::new(),
                    message: "Input outputs require a declared before source adapter".to_string(),
                });
            }
        };
        Ok(ModClientInput {
            scope,
            phase,
            calls,
            outputs: Some(entry.field("outputs")?.list(|value| read_output(&value))?),
        })
    })
}

/// One client output declaration.
#[derive(Clone, Debug, PartialEq)]
pub enum ModClientOutput<Scalar, Vector> {
    ViewOffsetField { field: Vector },
    ViewOffsetHeight { height: Scalar },
    BodyShape { min: Vector, max: Vector },
    MovementMode {
        field: Scalar,
        mask: Option<i64>,
        values: Vec<(f64, String)>,
    },
    Stance {
        field: Scalar,
        mask: Option<i64>,
        values: Vec<(f64, bool)>,
    },
}

/// Read client output declarations.
pub fn read_client_output_declarations<Scalar, Vector>(
    reader: &SaveReader<'_>,
    scalar: impl Fn(&SaveReader<'_>) -> Result<Scalar, SaveFormatError>,
    vector: impl Fn(&SaveReader<'_>) -> Result<Vector, SaveFormatError>,
) -> Result<Vec<ModClientOutput<Scalar, Vector>>, SaveFormatError> {
    reader.list(|entry| {
        let kind = entry
            .field("kind")?
            .choice(&["view-offset", "movement-mode", "stance", "body-shape"])?;
        if kind == "body-shape" {
            return Ok(ModClientOutput::BodyShape {
                min: vector(&entry.field("min")?)?,
                max: vector(&entry.field("max")?)?,
            });
        }
        if kind == "view-offset" {
            if entry.field("height")?.raw().is_none() {
                return Ok(ModClientOutput::ViewOffsetField {
                    field: vector(&entry.field("field")?)?,
                });
            }
            if entry.field("field")?.raw().is_some() {
                let height = entry.field("height")?;
                return height.fail("view offset must declare a vector or a scalar height, not both");
            }
            return Ok(ModClientOutput::ViewOffsetHeight {
                height: scalar(&entry.field("height")?)?,
            });
        }
        let field = scalar(&entry.field("field")?)?;
        let mask_field = entry.field("mask")?;
        let mask = if mask_field.raw().is_none() {
            None
        } else {
            Some(mask_field.integer(1)?)
        };
        if kind == "movement-mode" {
            Ok(ModClientOutput::MovementMode {
                field,
                mask,
                values: entry.field("values")?.list(|value| {
                    Ok((
                        value.field("value")?.finite()?,
                        value.field("mode")?.choice(&["normal", "noclip", "freeze"])?,
                    ))
                })?,
            })
        } else {
            Ok(ModClientOutput::Stance {
                field,
                mask,
                values: entry.field("values")?.list(|value| {
                    Ok((
                        value.field("value")?.finite()?,
                        value.field("crouched")?.boolean()?,
                    ))
                })?,
            })
        }
    })
}

/// One pickup write.
#[derive(Clone, Debug, PartialEq)]
pub enum PickupWrite {
    Protection { channel: String },
    Inventory { item: String, fields: String },
}

/// One pickup operation.
#[derive(Clone, Debug, PartialEq)]
pub enum PickupOperation<Call> {
    BooleanGrant { grant: Call },
    GateThenGrant { gate: Call, grant: Call, grant_accepts: String },
}

/// Item action calls: a use call and/or a drop call.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceItemActionCalls<Call> {
    pub use_: Option<Call>,
    pub drop: Option<Call>,
}

/// Read item actions; at least one of use/drop must be present.
pub fn read_item_actions<Call>(
    reader: &SaveReader<'_>,
    read_call: impl Fn(&SaveReader<'_>) -> Result<Call, SaveFormatError>,
) -> Result<SourceItemActionCalls<Call>, SaveFormatError> {
    let use_field = reader.field("use")?;
    let drop_field = reader.field("drop")?;
    if use_field.raw().is_none() && drop_field.raw().is_none() {
        return reader.fail("Item actions require an original use or drop call");
    }
    Ok(SourceItemActionCalls {
        use_: if use_field.raw().is_none() {
            None
        } else {
            Some(read_call(&use_field)?)
        },
        drop: if drop_field.raw().is_none() {
            None
        } else {
            Some(read_call(&drop_field)?)
        },
    })
}

/// One mod pickup rule.
#[derive(Clone, Debug, PartialEq)]
pub struct ModPickupRule<Call> {
    pub id: String,
    pub offered: Vec<String>,
    pub writes: Vec<PickupWrite>,
    pub operation: PickupOperation<Call>,
}

fn pickup_write(reader: &SaveReader<'_>, legacy: bool) -> Result<PickupWrite, SaveFormatError> {
    if reader.field("kind")?.choice(&["protection", "inventory"])? == "protection" {
        Ok(PickupWrite::Protection {
            channel: reader.field("channel")?.choice(&["regular", "powered"])?,
        })
    } else {
        Ok(PickupWrite::Inventory {
            item: namespaced(&reader.field("item")?)?,
            fields: if legacy {
                "count".to_string()
            } else {
                reader
                    .field("fields")?
                    .choice(&["count", "capacity", "count-and-capacity"])?
            },
        })
    }
}

/// Read one mod pickup rule.
pub fn read_mod_pickup_rule<Call>(
    reader: &SaveReader<'_>,
    read_call: impl Fn(&SaveReader<'_>) -> Result<Call, SaveFormatError>,
) -> Result<ModPickupRule<Call>, SaveFormatError> {
    let id = reader.field("id")?.string()?;
    let offered = reader
        .field("offered")?
        .list(|entry| namespaced(&entry))?;
    let mut seen = std::collections::HashSet::new();
    if id.is_empty() || offered.is_empty() || offered.iter().any(|item| !seen.insert(item)) {
        return reader.fail("Pickup rule requires an id and distinct offered items");
    }
    let resource = reader.field("resource")?;
    if resource.raw().is_some() && reader.field("writes")?.raw().is_some() {
        return reader.fail("Pickup rule has both resource and writes");
    }
    let writes_field = reader.field("writes")?;
    let writes = if writes_field.raw().is_none() {
        vec![pickup_write(&resource, true)?]
    } else {
        writes_field.list(|value| pickup_write(&value, false))?
    };
    if writes.is_empty() {
        return reader.fail("Pickup rule requires a nonempty write set");
    }
    let mut keys = std::collections::HashSet::new();
    for write in &writes {
        let key = match write {
            PickupWrite::Protection { channel } => format!("protection:{channel}"),
            PickupWrite::Inventory { item, .. } => format!("inventory:{item}"),
        };
        if !keys.insert(key) {
            return reader.fail("Pickup rule has duplicate resource writes");
        }
    }
    let operation = reader.field("operation")?;
    let grant = read_call(&operation.field("grant")?)?;
    let operation = if operation.field("kind")?.choice(&["boolean-grant", "gate-then-grant"])? == "boolean-grant" {
        PickupOperation::BooleanGrant { grant }
    } else {
        PickupOperation::GateThenGrant {
            gate: read_call(&operation.field("gate")?)?,
            grant,
            grant_accepts: operation
                .field("grantAccepts")?
                .choice(&["nonzero", "always"])?,
        }
    };
    Ok(ModPickupRule {
        id,
        offered,
        writes,
        operation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn client_input() {
        let value = json!([{
            "scope": "client-command",
            "phase": "before",
            "calls": [{"kind": "float", "value": 1.0}],
            "outputs": [{"kind": "stance"}],
        }]);
        let parsed = read_mod_client_input(
            &SaveReader::with_path(&value, "i"),
            |reader| reader.string(),
            Some(|reader: &SaveReader<'_>| reader.string()),
        );
        assert!(parsed.is_err());
        let value = json!([{
            "scope": "client-command",
            "phase": "before",
            "calls": [],
        }]);
        let parsed = read_mod_client_input(
            &SaveReader::with_path(&value, "i"),
            |reader| reader.string(),
            None::<fn(&SaveReader<'_>) -> Result<String, SaveFormatError>>,
        )
        .unwrap();
        assert_eq!(parsed[0].scope, "client-command");
        assert_eq!(parsed[0].outputs, None);
    }

    #[test]
    fn client_outputs() {
        let value = json!([{"kind": "body-shape", "min": "a", "max": "b"}]);
        let parsed = read_client_output_declarations(
            &SaveReader::with_path(&value, "o"),
            |reader| reader.string(),
            |reader| reader.string(),
        )
        .unwrap();
        match &parsed[0] {
            ModClientOutput::BodyShape { min, max } => {
                assert_eq!(min, "a");
                assert_eq!(max, "b");
            }
            _ => panic!("expected body-shape"),
        }
    }

    #[test]
    #[test]
    fn item_actions() {
        let value = json!({"use": "use-call"});
        let parsed = read_item_actions(&SaveReader::with_path(&value, "a"), |reader| reader.string()).unwrap();
        assert_eq!(parsed.use_.as_deref(), Some("use-call"));
        assert_eq!(parsed.drop, None);
        let empty = json!({});
        assert!(read_item_actions(&SaveReader::with_path(&empty, "a"), |reader| reader.string()).is_err());
    }

    #[test]
    fn pickup_rules() {
        let rule = json!({
            "id": "cells",
            "offered": ["q2:item/cells"],
            "resource": {"kind": "inventory", "item": "q2:item/cells"},
            "operation": {"kind": "boolean-grant", "grant": {"kind": "float", "value": 1.0}},
        });
        let parsed = read_mod_pickup_rule(&SaveReader::with_path(&rule, "p"), |reader| reader.string());
        assert!(parsed.is_err());
        let rule = json!({
            "id": "cells",
            "offered": ["q2:item/cells"],
            "resource": {"kind": "inventory", "item": "q2:item/cells"},
            "operation": {"kind": "boolean-grant", "grant": "go"},
        });
        let parsed = read_mod_pickup_rule(&SaveReader::with_path(&rule, "p"), |reader| reader.string()).unwrap();
        assert_eq!(parsed.id, "cells");
        assert_eq!(parsed.writes.len(), 1);
    }
}
