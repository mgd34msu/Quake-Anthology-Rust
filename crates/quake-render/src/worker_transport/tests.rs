// SPDX-License-Identifier: GPL-2.0-or-later
//! Transport codec tests: `decodeMessage`/`decodeFailure`/
//! `restoreFailure` against hand-built wire records mirroring
//! `worker-transport.ts` shapes.

use crate::worker_protocol::WireValue;
use crate::worker_transport::{
    decode_failure, decode_message, decode_response, restore_failure, RestoredError,
    WorkerFailureKind, WorkerMessage, WorkerResponse,
};

#[test]
fn decode_dispatch_message() {
    let message = WireValue::record(vec![
        ("kind", WireValue::text("dispatch")),
        ("sequence", WireValue::Number(3.0)),
        ("parent", WireValue::Null),
        ("payload", WireValue::Number(7.0)),
    ]);
    assert_eq!(
        decode_message(&message),
        Ok(WorkerMessage::Dispatch {
            sequence: 3,
            parent: None,
            payload: WireValue::Number(7.0),
        })
    );
}

#[test]
fn decode_close_message_has_no_parent() {
    let message = WireValue::record(vec![
        ("kind", WireValue::text("close")),
        ("sequence", WireValue::Number(9.0)),
    ]);
    assert_eq!(
        decode_message(&message),
        Ok(WorkerMessage::Close { sequence: 9 })
    );
}

#[test]
fn decode_complete_with_success_response() {
    let message = WireValue::record(vec![
        ("kind", WireValue::text("complete")),
        ("sequence", WireValue::Number(4.0)),
        ("parent", WireValue::Null),
        (
            "response",
            WireValue::record(vec![
                ("kind", WireValue::text("success")),
                ("payload", WireValue::Number(1.0)),
            ]),
        ),
    ]);
    assert_eq!(
        decode_message(&message),
        Ok(WorkerMessage::Complete {
            sequence: 4,
            parent: None,
            response: WorkerResponse::Success {
                payload: WireValue::Number(1.0),
            },
        })
    );
}

#[test]
fn decode_host_failure() {
    let failure = WireValue::record(vec![
        ("kind", WireValue::text("host")),
        ("token", WireValue::Number(5.0)),
    ]);
    assert_eq!(
        decode_failure(&failure),
        Ok(WorkerFailureKind::Host { token: 5 })
    );
    assert_eq!(
        restore_failure(&WorkerFailureKind::Host { token: 5 }),
        RestoredError::Host { token: 5 }
    );
}

#[test]
fn restore_error_kinds_by_name() {
    let failure = WorkerFailureKind::Error {
        name: "RangeError".to_string(),
        message: "bad range".to_string(),
    };
    assert_eq!(
        restore_failure(&failure),
        RestoredError::Range {
            name: "RangeError".to_string(),
            message: "bad range".to_string(),
        }
    );
    let failure = WorkerFailureKind::Error {
        name: "TypeError".to_string(),
        message: "bad type".to_string(),
    };
    assert_eq!(
        restore_failure(&failure),
        RestoredError::Type {
            name: "TypeError".to_string(),
            message: "bad type".to_string(),
        }
    );
    let failure = WorkerFailureKind::Error {
        name: "Error".to_string(),
        message: "bad".to_string(),
    };
    assert_eq!(
        restore_failure(&failure),
        RestoredError::Generic {
            name: "Error".to_string(),
            message: "bad".to_string(),
        }
    );
}

#[test]
fn decode_failure_response_round_trip() {
    let response = WireValue::record(vec![
        ("kind", WireValue::text("failure")),
        (
            "failure",
            WireValue::record(vec![
                ("kind", WireValue::text("error")),
                ("name", WireValue::text("Error")),
                ("message", WireValue::text("boom")),
            ]),
        ),
    ]);
    assert_eq!(
        decode_response(&response),
        Ok(WorkerResponse::Failure {
            failure: WorkerFailureKind::Error {
                name: "Error".to_string(),
                message: "boom".to_string(),
            },
        })
    );
}

#[test]
fn invalid_sequences_rejected() {
    for bad in [0.0, -1.0, 1.5, f64::INFINITY] {
        let message = WireValue::record(vec![
            ("kind", WireValue::text("close")),
            ("sequence", WireValue::Number(bad)),
        ]);
        assert_eq!(
            decode_message(&message),
            Err(crate::worker_protocol::WireError(
                "Invalid render thread message sequence".to_string()
            )),
            "sequence {bad} must be rejected"
        );
    }
}
