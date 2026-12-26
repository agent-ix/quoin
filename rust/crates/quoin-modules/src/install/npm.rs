// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! npm-specific source resolution for installation.

use std::path::Path;

use super::support::ResolvedSource;
use crate::error::ModulesError;
pub(super) use crate::npm::{HttpNpmTransport, NpmTransport};
use crate::source::Source;

pub(super) static HTTP_NPM_TRANSPORT: HttpNpmTransport = HttpNpmTransport;

pub(super) fn resolve_source(
    cache_root: &Path,
    source: &Source,
    transport: &dyn NpmTransport,
) -> Result<ResolvedSource, ModulesError> {
    let Source::Npm { package, .. } = source else {
        return Err(ModulesError::UnsupportedSource {
            source_type: source.type_name(),
        });
    };
    Ok(ResolvedSource {
        dir: crate::npm::resolve_package(cache_root, source, transport)?,
        requested_ref: None,
        source: Source::Npm {
            package: package.clone(),
            version: None,
            registry: None,
        },
    })
}
