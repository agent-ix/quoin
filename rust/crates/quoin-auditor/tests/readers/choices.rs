// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The properties of the readers of customer files, over inputs that are made
//! from bytes.
//!
//! `rust/fuzz` includes these modules, so that a fuzzer and the tests here
//! judge a reader by the same rule. Each `check` writes a document from a list
//! of facts, has the product read it, and compares what it read with that list:
//! the document is refused, or nothing in it is lost or read as better than it
//! is.

use std::collections::BTreeSet;
use std::slice::Iter;

/// Decisions read from bytes. After the last byte every decision is the first
/// one, which is the plainest, so a shorter input makes a simpler document.
pub(crate) struct Choices<'a>(Iter<'a, u8>);

impl<'a> Choices<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self(bytes.iter())
    }

    /// A number below `bound`, which is at most 256.
    pub(crate) fn below(&mut self, bound: usize) -> usize {
        usize::from(self.0.next().copied().unwrap_or(0)) % bound
    }

    /// True for one byte in so many, and never after the last byte.
    pub(crate) fn one_in(&mut self, times: usize) -> bool {
        self.below(times) + 1 == times
    }

    pub(crate) fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        *from
            .get(self.below(from.len()))
            .expect("the number is below the length")
    }

    /// A place in a text of so many bytes, before its end.
    pub(crate) fn place(&mut self, length: usize) -> usize {
        (self.below(256) * 256 + self.below(256)) % length.max(1)
    }
}

/// What a check found.
#[derive(Debug, Default)]
pub(crate) struct Checked {
    /// The open tickets whose defect this document can meet.
    pub(crate) tickets: BTreeSet<&'static str>,
    /// What the document has, for counting that the inputs reach it.
    pub(crate) has: BTreeSet<&'static str>,
    /// How the reader broke the rule, with the document.
    pub(crate) broken: Option<String>,
}

impl Checked {
    pub(crate) fn has(&mut self, what: &'static str) {
        self.has.insert(what);
    }

    /// The document has something that an open ticket is about.
    pub(crate) fn ticket(&mut self, ticket: &'static str, what: &'static str) {
        self.tickets.insert(ticket);
        self.has(what);
    }

    /// Hold what was read against what the document says. `None` is a refusal.
    pub(crate) fn compare<T: PartialEq + std::fmt::Debug>(
        &mut self,
        document: &str,
        got: Result<T, String>,
        want: Option<&T>,
    ) {
        self.has(if want.is_some() { "sound" } else { "to refuse" });
        let broken = match (&got, want) {
            (Ok(got), Some(want)) => got != want,
            (Err(_), None) => false,
            _ => true,
        };
        if broken {
            self.broken = Some(format!("read {got:?}\nnot  {want:?}\nof {document}"));
        }
    }
}
