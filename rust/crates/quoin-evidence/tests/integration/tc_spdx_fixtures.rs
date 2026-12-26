// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! SPDX examples in both wire formats project the same inventory (FR-041).

#![allow(
    clippy::expect_used,
    reason = "test assertions report mismatches in the SPDX example fixtures"
)]

use ix_trace_rs::trace;
use quoin_evidence::adapters::{DeclaredLicence, read_inventory};

const SPDX_2_3: &str = include_str!("../../../../../tests/fixtures/evidence/spdx-example8-23.json");
const SPDX_3: &str = include_str!("../../../../../tests/fixtures/evidence/spdx-example8-30.json");

#[trace("FR-041-AC-10", "FR-041-AC-11")]
#[test]
fn tc_2436_example8_build_spdx23_and_spdx3_have_the_same_exact_components() {
    let mut old = read_inventory(SPDX_2_3)
        .expect("SPDX 2.3 example")
        .components;
    let mut new = read_inventory(SPDX_3).expect("SPDX 3 example").components;
    old.sort_by(|left, right| left.symbol.cmp(&right.symbol));
    new.sort_by(|left, right| left.symbol.cmp(&right.symbol));
    assert_eq!(old.len(), 6);
    assert_eq!(old, new);
    assert_eq!(
        old.iter()
            .map(|component| component.symbol.as_str())
            .collect::<Vec<_>>(),
        [
            "Apache Log4j API",
            "Apache Log4j Core",
            "Apache Log4j SLF4J Binding",
            "JUnit@3.8.1",
            "SLF4J API Module",
            "examplemaven@0.0.1"
        ]
    );
    let junit = old
        .iter()
        .find(|component| component.symbol == "JUnit@3.8.1")
        .expect("JUnit component");
    assert_eq!(junit.licences, [DeclaredLicence::Id("CPL-1.0".to_owned())]);
    let example = old
        .iter()
        .find(|component| component.symbol == "examplemaven@0.0.1")
        .expect("example Maven component");
    assert_eq!(
        example.licences,
        [DeclaredLicence::Id("Apache-2.0".to_owned())]
    );
    assert_eq!(example.supplier.as_deref(), Some("SPDX"));
    assert!(
        old.iter()
            .filter(|component| component.symbol.starts_with("Apache Log4j")
                || component.symbol == "SLF4J API Module")
            .all(|component| component.licences.is_empty())
    );
}
