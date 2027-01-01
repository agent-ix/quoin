// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The native operations can only be driven by the enrolled host.
use ix_trace_rs::trace;
use quoin_core::error::CoreErrorCode;
use quoin_core::runtime::{RuntimeSettings, dispatch};
use serde_json::json;

#[test]
#[trace("FR-312-AC-1", "FR-312-AC-3", "FR-312-AC-4")]
fn tc_m70_unenrolled_dispatch_cannot_install_a_caller_supplied_owner() {
    let locator = json!({
        "subject":{"candidate":{
            "subject":{"kind":"head","issuer":"ix://agent-ix/ix-board","issued_id":"candidate"},
            "revision":"head-1"
        }},
        "original":{"issuer":"ix://agent-ix/ix-board","event_id":"7e63db26-d567-42aa-ac5c-7ae939d7b7a9"},
        "expected_version":0
    });
    let settings = RuntimeSettings::default();
    for op in [
        "assurance_depth.submit",
        "assurance_depth.original",
        "assurance_depth.current",
        "assurance_depth.reconcile",
    ] {
        let native = dispatch(op, &locator, &settings);
        assert!(
            matches!(&native,Err(error) if error.code==CoreErrorCode::Refused),
            "{op}: {native:?}"
        );
        let serde_json::Value::Object(mut fields) = locator.clone() else {
            unreachable!()
        };
        fields.insert("owner".into(), json!("caller"));
        let injected = serde_json::Value::Object(fields);
        let response = dispatch(op, &injected, &settings);
        assert!(
            matches!(&response,Err(error) if error.code==CoreErrorCode::BadRequest),
            "{op}: {response:?}"
        );
    }
}
