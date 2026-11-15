// SPDX-License-Identifier: GPL-2.0-or-later
//! Render-thread message codec. Port of `src/render/worker-transport.ts`
//! message/failure decode (`decodeMessage`/`decodeFailure`/
//! `decodeResponse`/`restoreFailure`) — the wire shapes only.
//!
//! `RenderWorkerTransport`/`servePort` (Worker/MessagePort threads,
//! SharedArrayBuffer atomics, host callbacks) are staged out: they need a
//! Rust threading model plus the GL/SDL platform. Payloads stage as
//! `WireValue` (the structured-clone product of `worker-protocol`).

use crate::worker_protocol::{
    wire_boolean, wire_integer, wire_list, wire_record, wire_string, WireError, WireValue,
};

/// `Failure` in `render/worker-transport.ts`.
#[derive(Debug, Clone, PartialEq)]
pub enum WorkerFailureKind {
    Host { token: u64 },
    Error { name: String, message: String },
}

/// `Response` in `render/worker-transport.ts`.
#[derive(Debug, Clone, PartialEq)]
pub enum WorkerResponse {
    Success { payload: WireValue },
    Failure { failure: WorkerFailureKind },
}

/// `Message` in `render/worker-transport.ts`.
#[derive(Debug, Clone, PartialEq)]
pub enum WorkerMessage {
    Request {
        sequence: u64,
        parent: Option<u64>,
        response: WorkerResponse,
    },
    Reply {
        sequence: u64,
        parent: Option<u64>,
        response: WorkerResponse,
    },
    Complete {
        sequence: u64,
        parent: Option<u64>,
        response: WorkerResponse,
    },
    Dispatch {
        sequence: u64,
        parent: Option<u64>,
        payload: WireValue,
    },
    Initialize {
        sequence: u64,
        parent: Option<u64>,
        payload: WireValue,
    },
    Close {
        sequence: u64,
    },
}

fn err(message: &str) -> WireError {
    WireError(message.to_string())
}

fn wire_sequence(value: &WireValue) -> Result<u64, WireError> {
    match value {
        WireValue::Number(next)
            if next.is_finite()
                && next.fract() == 0.0
                && *next > 0.0
                && *next <= 9007199254740991.0 =>
        {
            Ok(*next as u64)
        }
        _ => Err(err("Invalid render thread message sequence")),
    }
}

/// `decodeFailure` in `render/worker-transport.ts`.
pub fn decode_failure(value: &WireValue) -> Result<WorkerFailureKind, WireError> {
    let input = wire_record(value).map_err(|_| err("Invalid render thread failure"))?;
    let kind = input
        .iter()
        .find(|(name, _)| name == "kind")
        .map(|(_, value)| value);
    let kind = match kind {
        Some(WireValue::Text(kind)) => kind.clone(),
        _ => return Err(err("Invalid render thread failure")),
    };
    if kind == "host" {
        let token = input
            .iter()
            .find(|(name, _)| name == "token")
            .map(|(_, value)| wire_sequence(value))
            .transpose()?
            .ok_or_else(|| err("Invalid render thread failure"))?;
        return Ok(WorkerFailureKind::Host { token });
    }
    let message = match input
        .iter()
        .find(|(name, _)| name == "message")
        .map(|(_, value)| value)
    {
        Some(WireValue::Text(message)) => message.clone(),
        _ => return Err(err("Invalid render thread error message")),
    };
    let name = match input.iter().find(|(name, _)| name == "name") {
        Some((_, WireValue::Text(name))) => name.clone(),
        _ => return Err(err("Invalid render thread error kind")),
    };
    if kind != "error" {
        return Err(err("Invalid render thread error kind"));
    }
    Ok(WorkerFailureKind::Error { name, message })
}

/// `decodeResponse` in `render/worker-transport.ts`.
pub fn decode_response(value: &WireValue) -> Result<WorkerResponse, WireError> {
    let input = wire_record(value).map_err(|_| err("Invalid render thread response"))?;
    match input
        .iter()
        .find(|(name, _)| name == "kind")
        .map(|(_, value)| value)
    {
        Some(WireValue::Text(kind)) if kind == "success" => {
            let payload = input
                .iter()
                .find(|(name, _)| name == "payload")
                .map(|(_, value)| value.clone())
                .unwrap_or(WireValue::Null);
            Ok(WorkerResponse::Success { payload })
        }
        Some(WireValue::Text(kind)) if kind == "failure" => {
            let failure = input
                .iter()
                .find(|(name, _)| name == "failure")
                .map(|(_, value)| decode_failure(value))
                .transpose()?
                .ok_or_else(|| err("Invalid render thread response"))?;
            Ok(WorkerResponse::Failure { failure })
        }
        _ => Err(err("Invalid render thread response kind")),
    }
}

/// `decodeMessage` in `render/worker-transport.ts`.
pub fn decode_message(value: &WireValue) -> Result<WorkerMessage, WireError> {
    let input = wire_record(value).map_err(|_| err("Invalid render thread message"))?;
    let kind = match input
        .iter()
        .find(|(name, _)| name == "kind")
        .map(|(_, value)| value)
    {
        Some(WireValue::Text(kind)) => kind.clone(),
        _ => return Err(err("Invalid render thread message kind")),
    };
    let sequence = input
        .iter()
        .find(|(name, _)| name == "sequence")
        .map(|(_, value)| wire_sequence(value))
        .transpose()?
        .ok_or_else(|| err("Invalid render thread message kind"))?;
    if kind == "close" {
        return Ok(WorkerMessage::Close { sequence });
    }
    let parent = match input
        .iter()
        .find(|(name, _)| name == "parent")
        .map(|(_, value)| value)
    {
        Some(WireValue::Null) => None,
        Some(value) => Some(wire_sequence(value)?),
        None => None,
    };
    let payload = input
        .iter()
        .find(|(name, _)| name == "payload")
        .map(|(_, value)| value.clone())
        .unwrap_or(WireValue::Null);
    let response = input
        .iter()
        .find(|(name, _)| name == "response")
        .map(|(_, value)| decode_response(value))
        .transpose()?;
    match kind.as_str() {
        "request" => Ok(WorkerMessage::Request {
            sequence,
            parent,
            response: response.ok_or_else(|| err("Invalid render thread message"))?,
        }),
        "reply" => Ok(WorkerMessage::Reply {
            sequence,
            parent,
            response: response.ok_or_else(|| err("Invalid render thread message"))?,
        }),
        "complete" => Ok(WorkerMessage::Complete {
            sequence,
            parent,
            response: response.ok_or_else(|| err("Invalid render thread message"))?,
        }),
        "dispatch" => Ok(WorkerMessage::Dispatch {
            sequence,
            parent,
            payload,
        }),
        "initialize" => Ok(WorkerMessage::Initialize {
            sequence,
            parent,
            payload,
        }),
        _ => Err(err("Invalid render thread message kind")),
    }
}

/// Restored worker error: `RangeError`/`TypeError`/generic `Error` with
/// the original `name` (`restoreFailure` in `render/worker-transport.ts`).
#[derive(Debug, Clone, PartialEq)]
pub enum RestoredError {
    Host { token: u64 },
    Range { name: String, message: String },
    Type { name: String, message: String },
    Generic { name: String, message: String },
}

/// `restoreFailure` in `render/worker-transport.ts`.
pub fn restore_failure(failure: &WorkerFailureKind) -> RestoredError {
    match failure {
        WorkerFailureKind::Host { token } => RestoredError::Host { token: *token },
        WorkerFailureKind::Error { name, message } => match name.as_str() {
            "RangeError" => RestoredError::Range {
                name: name.clone(),
                message: message.clone(),
            },
            "TypeError" => RestoredError::Type {
                name: name.clone(),
                message: message.clone(),
            },
            _ => RestoredError::Generic {
                name: name.clone(),
                message: message.clone(),
            },
        },
    }
}

/// Reuse the protocol validators so transport rejects with the same
/// strings where the shapes overlap (kept for call-site symmetry).
#[allow(dead_code)]
fn _unused(v: &WireValue) -> Result<(), WireError> {
    let _ = wire_integer(v)?;
    let _ = wire_boolean(v)?;
    let _ = wire_string(v)?;
    let _ = wire_list(v)?;
    Ok(())
}

#[cfg(test)]
mod tests;
