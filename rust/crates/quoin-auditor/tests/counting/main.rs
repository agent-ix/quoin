// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The rule that decides which recorded tests still count (FR-030), compared
//! with a reference model of the requirement text.
#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "a test stops at the first thing that is not as it says"
)]
#![allow(
    clippy::too_many_lines,
    reason = "a table of cases is read as one list"
)]

mod cases;
mod histories;
mod model;
mod model_agrees_with_the_text;
mod product;
mod product_agrees_with_the_model;
