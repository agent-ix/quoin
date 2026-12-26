// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The macro that declares an opaque string identity, and the one identity a
//! run entry holds.

/// Declares one opaque string identity.
///
/// The optional `schema = "Name"` renames the type **in the boundary schema
/// only** (never in serde, which is `transparent` either way). It exists
/// because `quoin-validators` also publishes an `ObligationId` across the same
/// boundary: schemars resolves a collision by appending a digit, so the two
/// would reach TypeScript as `ObligationId` and `ObligationId2` with nothing
/// saying which is which — and which one got the digit would depend on
/// registration order, so adding an unrelated type could silently swap them.
#[macro_export]
macro_rules! opaque_id {
    ($name:ident, $what:literal) => {
        $crate::opaque_id!(@declare $name, $what,);
    };
    ($name:ident, $what:literal, schema = $schema:literal) => {
        $crate::opaque_id!(@declare $name, $what, #[cfg_attr(feature = "schema", schemars(rename = $schema))]);
    };
    (@declare $name:ident, $what:literal, $($rename:tt)*) => {
        #[doc = concat!("A ", $what, ".")]
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[derive(serde::Serialize, serde::Deserialize)]
        #[serde(transparent)]
        #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
        $($rename)*
        pub struct $name(String);

        impl $name {
            #[doc = concat!("Take a ", $what, " from a caller that already has one.")]
            #[must_use]
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            /// The value as it is spelled on disk.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(&self.0)
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                value.0
            }
        }
    };
}

opaque_id!(SymbolId, "FR-051 stable symbol identity");
