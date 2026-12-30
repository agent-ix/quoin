// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! npm-specific source resolution for installation.

use std::path::Path;

use super::support::ResolvedSource;
use crate::error::ModulesError;
pub(super) use crate::npm::{HttpNpmTransport, NpmRegistries, NpmTransport};
use crate::source::Source;

pub(super) static HTTP_NPM_TRANSPORT: HttpNpmTransport = HttpNpmTransport;

pub(super) fn resolve_source(
    cache_root: &Path,
    source: &Source,
    registries: &NpmRegistries,
    transport: &dyn NpmTransport,
) -> Result<ResolvedSource, ModulesError> {
    let Source::Npm { package, .. } = source else {
        return Err(ModulesError::UnsupportedSource {
            source_type: source.type_name(),
        });
    };
    let (dir, registry) = crate::npm::resolve_package(cache_root, source, registries, transport)?;
    Ok(ResolvedSource {
        dir,
        requested_ref: None,
        source: Source::Npm {
            package: package.clone(),
            version: None,
            registry,
        },
    })
}
