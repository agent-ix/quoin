// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! npm registry transport and bounded package extraction (FR-187).

use std::fs;
use std::io::Read;
#[cfg(test)]
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::blocking::{Client, Response};
use reqwest::redirect::Policy;
use serde_json::Value;
use tempfile::Builder;
use url::Url;

mod archive;
mod npmrc;

use crate::error::ModulesError;
use crate::source::Source;
use archive::extract_package;
#[cfg(test)]
use archive::package_relative_path;
pub use npmrc::NpmRegistries;
pub(crate) use npmrc::NpmRegistry;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_METADATA_BYTES: u64 = 16 << 20;
const MAX_TARBALL_BYTES: u64 = 64 << 20;
const MAX_EXTRACTED_BYTES: u64 = 512 << 20;
const MAX_ARCHIVE_ENTRIES: u64 = 10_000;

/// A response from an npm registry.
pub(crate) struct NpmResponse {
    pub(crate) final_url: Url,
    pub(crate) body: Vec<u8>,
}

/// Bounded GET seam for registry and tarball responses.
pub(crate) trait NpmTransport {
    /// Fetch one URL of `registry`, returning at most `limit` bytes and its final URL.
    fn get(
        &self,
        registry: &NpmRegistry,
        url: &Url,
        limit: u64,
    ) -> Result<NpmResponse, ModulesError>;
}

/// The production HTTPS transport. Redirects stay inside the registry.
pub(crate) struct HttpNpmTransport;

impl NpmTransport for HttpNpmTransport {
    fn get(
        &self,
        registry: &NpmRegistry,
        url: &Url,
        limit: u64,
    ) -> Result<NpmResponse, ModulesError> {
        if !registry.covers(url) {
            return Err(ModulesError::NpmRegistryUnsupported);
        }
        let allowed = registry.clone();
        let client = Client::builder()
            .https_only(true)
            .timeout(REQUEST_TIMEOUT)
            .redirect(Policy::custom(move |attempt| {
                if allowed.covers(attempt.url()) {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .build()
            .map_err(|error| ModulesError::NpmTransport {
                detail: error.to_string(),
            })?;
        let mut request = client.get(url.clone());
        if let Some(token) = registry.token() {
            request = request.bearer_auth(token);
        }
        let response = request
            .send()
            .map_err(|error| map_transport_error(&error))?;
        if matches!(response.status().as_u16(), 401 | 403) && !registry.is_public() {
            return Err(ModulesError::NpmTransport {
                detail: format!(
                    "{} refused access (HTTP {}); check the token for it in your .npmrc",
                    registry.base(),
                    response.status().as_u16()
                ),
            });
        }
        if !response.status().is_success() {
            return Err(ModulesError::NpmTransport {
                detail: format!("registry returned HTTP {}", response.status().as_u16()),
            });
        }
        let final_url = response.url().clone();
        if !registry.covers(&final_url) {
            return Err(ModulesError::NpmRegistryUnsupported);
        }
        let body = read_bounded_response(response, limit)?;
        Ok(NpmResponse { final_url, body })
    }
}

/// Resolve an npm source into an extracted package directory, and the address of
/// the registry that served it when that isn't public npm.
pub(crate) fn resolve_package(
    cache_root: &Path,
    source: &Source,
    registries: &NpmRegistries,
    transport: &dyn NpmTransport,
) -> Result<(PathBuf, Option<String>), ModulesError> {
    let Source::Npm {
        package,
        version,
        registry: recorded,
    } = source
    else {
        return Err(ModulesError::UnsupportedSource {
            source_type: source.type_name(),
        });
    };

    // A source that names its registry comes from there or not at all, so a
    // private package is never replaced by a public one with the same name.
    let registry = registries.for_package(package)?;
    if recorded
        .as_ref()
        .is_some_and(|recorded| Url::parse(recorded).ok().as_ref() != Some(registry.base()))
    {
        return Err(ModulesError::NpmRegistryUnsupported);
    }
    if version.as_ref().is_some_and(String::is_empty) {
        return Err(ModulesError::InvalidSourceField {
            field: "version",
            rule: crate::error::SourceFieldRule::NonEmpty,
        });
    }

    let metadata_url = metadata_url(&registry, package, version.as_deref())?;
    let metadata_response = transport.get(&registry, &metadata_url, MAX_METADATA_BYTES)?;
    validate_url(&registry, &metadata_response.final_url)?;
    if u64::try_from(metadata_response.body.len()).unwrap_or(u64::MAX) > MAX_METADATA_BYTES {
        return Err(resource_bound(
            "npm metadata bytes",
            metadata_response.body.len(),
            MAX_METADATA_BYTES,
        ));
    }
    let metadata: Value = serde_json::from_slice(&metadata_response.body).map_err(|error| {
        ModulesError::NpmMetadata {
            detail: error.to_string(),
        }
    })?;
    let tarball = tarball_url(&metadata, version.as_deref())?;
    validate_url(&registry, &tarball)?;

    let archive_response = transport.get(&registry, &tarball, MAX_TARBALL_BYTES)?;
    validate_url(&registry, &archive_response.final_url)?;
    if u64::try_from(archive_response.body.len()).unwrap_or(u64::MAX) > MAX_TARBALL_BYTES {
        return Err(resource_bound(
            "npm compressed tarball bytes",
            archive_response.body.len(),
            MAX_TARBALL_BYTES,
        ));
    }

    let npm_cache = cache_root.join("npm");
    fs::create_dir_all(&npm_cache).map_err(|source| ModulesError::MaterializeFailed {
        target: npm_cache.clone(),
        source,
    })?;
    let extracted = Builder::new()
        .prefix("package-")
        .tempdir_in(&npm_cache)
        .map_err(|source| ModulesError::MaterializeFailed {
            target: npm_cache.clone(),
            source,
        })?;
    extract_package(&archive_response.body, extracted.path())?;
    let served_by = (!registry.is_public()).then(|| registry.base().to_string());
    Ok((extracted.keep(), served_by))
}

fn metadata_url(
    registry: &NpmRegistry,
    package: &str,
    version: Option<&str>,
) -> Result<Url, ModulesError> {
    let mut url = registry.base().clone();
    {
        let mut segments = url
            .path_segments_mut()
            .map_err(|()| ModulesError::NpmMetadata {
                detail: "registry URL cannot accept package path segments".to_owned(),
            })?;
        segments.pop_if_empty().push(package);
        if let Some(version) = version {
            segments.push(version);
        }
    }
    Ok(url)
}

fn tarball_url(metadata: &Value, requested_version: Option<&str>) -> Result<Url, ModulesError> {
    let selected = if let Some(version) = requested_version {
        metadata
            .get("version")
            .and_then(Value::as_str)
            .filter(|actual| *actual == version)
            .ok_or_else(|| ModulesError::NpmMetadata {
                detail: format!("registry did not return requested version {version:?}"),
            })?;
        metadata
    } else {
        let version = metadata
            .get("dist-tags")
            .and_then(|tags| tags.get("latest"))
            .and_then(Value::as_str)
            .ok_or_else(|| ModulesError::NpmMetadata {
                detail: "registry metadata has no latest dist-tag".to_owned(),
            })?;
        metadata
            .get("versions")
            .and_then(|versions| versions.get(version))
            .ok_or_else(|| ModulesError::NpmMetadata {
                detail: format!("latest release {version:?} is absent from versions"),
            })?
    };
    let raw_url = selected
        .get("dist")
        .and_then(|dist| dist.get("tarball"))
        .and_then(Value::as_str)
        .ok_or_else(|| ModulesError::NpmMetadata {
            detail: "selected release has no dist.tarball URL".to_owned(),
        })?;
    Url::parse(raw_url).map_err(|error| ModulesError::NpmMetadata {
        detail: format!("dist.tarball URL is invalid: {error}"),
    })
}

fn validate_url(registry: &NpmRegistry, url: &Url) -> Result<(), ModulesError> {
    if registry.covers(url) {
        Ok(())
    } else {
        Err(ModulesError::NpmRegistryUnsupported)
    }
}

fn read_bounded_response(response: Response, limit: u64) -> Result<Vec<u8>, ModulesError> {
    if response
        .content_length()
        .is_some_and(|length| length > limit)
    {
        let observed =
            usize::try_from(response.content_length().unwrap_or(u64::MAX)).unwrap_or(usize::MAX);
        return Err(resource_bound("npm response bytes", observed, limit));
    }
    let read_limit = limit.saturating_add(1);
    let mut body = Vec::new();
    response
        .take(read_limit)
        .read_to_end(&mut body)
        .map_err(|error| map_body_read_error(&error))?;
    if u64::try_from(body.len()).unwrap_or(u64::MAX) > limit {
        return Err(resource_bound("npm response bytes", body.len(), limit));
    }
    Ok(body)
}

fn map_transport_error(error: &reqwest::Error) -> ModulesError {
    if error.is_timeout() {
        ModulesError::NpmTimeout
    } else {
        ModulesError::NpmTransport {
            detail: error.to_string(),
        }
    }
}

fn map_body_read_error(error: &std::io::Error) -> ModulesError {
    if error.kind() == std::io::ErrorKind::TimedOut {
        ModulesError::NpmTimeout
    } else {
        ModulesError::NpmTransport {
            detail: error.to_string(),
        }
    }
}

pub(super) fn resource_bound(what: &'static str, observed: usize, limit: u64) -> ModulesError {
    ModulesError::ResourceBoundExceeded {
        what,
        observed: u64::try_from(observed).unwrap_or(u64::MAX),
        limit,
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        reason = "in a test, a panic IS the failure report; the production lints stand"
    )]

    use std::collections::VecDeque;
    use std::io::Cursor;
    use std::sync::Mutex;

    use flate2::Compression;
    use flate2::write::GzEncoder;
    use ix_trace_rs::trace;

    use super::*;

    struct FixtureTransport {
        responses: Mutex<VecDeque<NpmResponse>>,
        requests: Mutex<Vec<Url>>,
    }

    impl FixtureTransport {
        fn new(responses: Vec<NpmResponse>) -> Self {
            Self {
                responses: Mutex::new(responses.into()),
                requests: Mutex::new(Vec::new()),
            }
        }

        fn requests(&self) -> Vec<Url> {
            self.requests.lock().expect("requests lock").clone()
        }
    }

    impl NpmTransport for FixtureTransport {
        fn get(
            &self,
            _registry: &NpmRegistry,
            url: &Url,
            _limit: u64,
        ) -> Result<NpmResponse, ModulesError> {
            self.requests
                .lock()
                .expect("requests lock")
                .push(url.clone());
            self.responses
                .lock()
                .expect("responses lock")
                .pop_front()
                .ok_or_else(|| ModulesError::NpmTransport {
                    detail: "unexpected extra request".to_owned(),
                })
        }
    }

    /// `resolve_package` for a user with no npm settings.
    fn resolve_public(
        cache_root: &Path,
        source: &Source,
        transport: &dyn NpmTransport,
    ) -> Result<PathBuf, ModulesError> {
        let registries = NpmRegistries::default();
        resolve_package(cache_root, source, &registries, transport).map(|(dir, served_by)| {
            assert_eq!(served_by, None);
            dir
        })
    }

    fn public() -> NpmRegistry {
        NpmRegistries::default()
            .for_package("demo")
            .expect("public npm")
    }

    fn response(url: &str, body: Vec<u8>) -> NpmResponse {
        NpmResponse {
            final_url: Url::parse(url).expect("response URL"),
            body,
        }
    }

    fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let encoder = GzEncoder::new(Vec::new(), Compression::default());
        let mut tarball = tar::Builder::new(encoder);
        for (path, contents) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(u64::try_from(contents.len()).expect("test file size"));
            header.set_mode(0o644);
            header.set_cksum();
            tarball
                .append_data(&mut header, path, Cursor::new(*contents))
                .expect("append archive file");
        }
        tarball
            .into_inner()
            .expect("finish tar")
            .finish()
            .expect("finish gzip")
    }

    fn raw_tarball(path: &str, size: u64, contents: &[u8]) -> Vec<u8> {
        let mut header = tar::Header::new_gnu();
        let path_bytes = path.as_bytes();
        assert!(path_bytes.len() < 100, "fixture path fits USTAR name field");
        header.as_mut_bytes()[..path_bytes.len()].copy_from_slice(path_bytes);
        header.set_size(size);
        header.set_mode(0o644);
        header.set_cksum();
        let mut raw = Vec::new();
        raw.extend_from_slice(header.as_bytes());
        raw.extend_from_slice(contents);
        let padding = (512 - (contents.len() % 512)) % 512;
        raw.resize(raw.len() + padding, 0);
        raw.resize(raw.len() + 1024, 0);
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&raw).expect("write raw tar bytes");
        encoder.finish().expect("finish gzip")
    }

    fn version_metadata(version: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "version": version,
            "dist": { "tarball": format!("https://registry.npmjs.org/demo/-/demo-{version}.tgz") }
        }))
        .expect("metadata JSON")
    }

    #[trace("FR-187-AC-1")]
    #[test]
    fn exact_version_uses_requested_endpoint_and_installs_package_tree() {
        let transport = FixtureTransport::new(vec![
            response(
                "https://registry.npmjs.org/demo/1.2.3",
                version_metadata("1.2.3"),
            ),
            response(
                "https://registry.npmjs.org/demo/-/demo-1.2.3.tgz",
                archive(&[("package/manifest.yaml", b"id: demo\n")]),
            ),
        ]);
        let temp = tempfile::tempdir().expect("temp cache");
        let extracted = resolve_public(
            temp.path(),
            &Source::Npm {
                package: "demo".to_owned(),
                version: Some("1.2.3".to_owned()),
                registry: None,
            },
            &transport,
        )
        .expect("package resolved");
        assert_eq!(
            transport.requests()[0].as_str(),
            "https://registry.npmjs.org/demo/1.2.3"
        );
        assert_eq!(
            fs::read(extracted.join("manifest.yaml")).expect("extracted manifest"),
            b"id: demo\n"
        );
    }

    #[trace("FR-187-AC-2")]
    #[test]
    fn unversioned_source_selects_latest_dist_tag() {
        let latest_tarball = "https://registry.npmjs.org/demo/-/demo-2.0.0.tgz";
        let transport = FixtureTransport::new(vec![
            response(
                "https://registry.npmjs.org/demo",
                serde_json::to_vec(&serde_json::json!({
                    "dist-tags": { "latest": "2.0.0" },
                    "versions": { "2.0.0": { "dist": { "tarball": latest_tarball } } }
                }))
                .expect("packument"),
            ),
            response(
                latest_tarball,
                archive(&[("package/manifest.yaml", b"id: demo\n")]),
            ),
        ]);
        let temp = tempfile::tempdir().expect("temp cache");
        resolve_public(
            temp.path(),
            &Source::Npm {
                package: "demo".to_owned(),
                version: None,
                registry: None,
            },
            &transport,
        )
        .expect("latest package resolved");
        assert_eq!(transport.requests()[1].as_str(), latest_tarball);
    }

    #[trace("FR-187-AC-3")]
    #[test]
    fn scoped_name_is_encoded_as_one_registry_segment() {
        let url = metadata_url(&public(), "@agent-ix/spec-objects-security", Some("0.13.0"))
            .expect("registry metadata URL");
        assert_eq!(
            url.as_str(),
            "https://registry.npmjs.org/@agent-ix%2Fspec-objects-security/0.13.0"
        );
    }

    #[trace("FR-187-AC-4")]
    #[test]
    fn registry_override_outside_public_origin_is_refused_before_request() {
        let temp = tempfile::tempdir().expect("temp cache");
        for override_url in [
            "http://registry.npmjs.org/",
            "https://example.org/",
            "https://registry.npmjs.org/custom/",
        ] {
            let transport = FixtureTransport::new(Vec::new());
            let error = resolve_public(
                temp.path(),
                &Source::Npm {
                    package: "demo".to_owned(),
                    version: None,
                    registry: Some(override_url.to_owned()),
                },
                &transport,
            )
            .expect_err("override must be refused");
            assert!(matches!(error, ModulesError::NpmRegistryUnsupported));
            assert_eq!(transport.requests(), [] as [reqwest::Url; 0]);
        }
    }

    #[trace("FR-187-AC-5", "FR-187-CON-2")]
    #[test]
    fn redirected_response_outside_public_origin_is_refused() {
        for final_url in ["http://registry.npmjs.org/demo", "https://example.org/demo"] {
            let transport =
                FixtureTransport::new(vec![response(final_url, version_metadata("1.0.0"))]);
            let temp = tempfile::tempdir().expect("temp cache");
            let error = resolve_public(
                temp.path(),
                &Source::Npm {
                    package: "demo".to_owned(),
                    version: Some("1.0.0".to_owned()),
                    registry: None,
                },
                &transport,
            )
            .expect_err("redirect must be refused");
            assert!(
                matches!(error, ModulesError::NpmRegistryUnsupported),
                "{final_url}"
            );
        }
    }

    /// Neither a tarball URL named by metadata nor a direct request leaves the
    /// public HTTPS registry. No request is made for either.
    #[trace("FR-187-CON-1")]
    #[test]
    fn requests_never_leave_the_public_https_registry() {
        for foreign in [
            "https://example.org/demo-1.0.0.tgz",
            "http://registry.npmjs.org/demo-1.0.0.tgz",
        ] {
            let metadata = serde_json::to_vec(&serde_json::json!({
                "version": "1.0.0",
                "dist": { "tarball": foreign }
            }))
            .expect("metadata JSON");
            let transport = FixtureTransport::new(vec![response(
                "https://registry.npmjs.org/demo/1.0.0",
                metadata,
            )]);
            let temp = tempfile::tempdir().expect("temp cache");
            let error = resolve_public(
                temp.path(),
                &Source::Npm {
                    package: "demo".to_owned(),
                    version: Some("1.0.0".to_owned()),
                    registry: None,
                },
                &transport,
            )
            .expect_err("foreign tarball must be refused");
            assert!(matches!(error, ModulesError::NpmRegistryUnsupported));
            assert_eq!(
                transport.requests(),
                [Url::parse("https://registry.npmjs.org/demo/1.0.0").expect("URL")]
            );
        }

        assert!(
            !public().covers(&Url::parse("http://registry.npmjs.org/demo-1.0.0.tgz").expect("URL"))
        );
        let direct = HttpNpmTransport.get(
            &public(),
            &Url::parse("https://example.org/demo-1.0.0.tgz").expect("URL"),
            1,
        );
        assert!(matches!(direct, Err(ModulesError::NpmRegistryUnsupported)));
    }

    #[trace("FR-187-AC-14", "FR-187-AC-18")]
    #[test]
    fn a_private_scope_is_served_by_its_registry_and_never_by_public_npm() {
        let base = "https://npm.example.org/acme/private/";
        let registries = NpmRegistries::parse_for_test(&format!("@acme:registry={base}"));
        let tarball = format!("{base}@acme/demo/-/demo-1.0.0.tgz");
        let source = |registry: Option<&str>| Source::Npm {
            package: "@acme/demo".to_owned(),
            version: Some("1.0.0".to_owned()),
            registry: registry.map(str::to_owned),
        };
        let metadata = serde_json::to_vec(&serde_json::json!({
            "version": "1.0.0",
            "dist": { "tarball": tarball }
        }))
        .expect("metadata JSON");
        let transport = FixtureTransport::new(vec![
            response(&format!("{base}@acme%2Fdemo/1.0.0"), metadata),
            response(
                &tarball,
                archive(&[("package/manifest.yaml", b"id: demo\n")]),
            ),
        ]);
        let temp = tempfile::tempdir().expect("temp cache");
        let (_, served_by) =
            resolve_package(temp.path(), &source(Some(base)), &registries, &transport)
                .expect("private package resolved");
        assert_eq!(served_by.as_deref(), Some(base));
        assert_eq!(
            transport
                .requests()
                .iter()
                .map(Url::as_str)
                .collect::<Vec<_>>(),
            [format!("{base}@acme%2Fdemo/1.0.0"), tarball]
        );

        // The record names the private registry, and this user has no setting.
        let transport = FixtureTransport::new(Vec::new());
        let error = resolve_public(temp.path(), &source(Some(base)), &transport)
            .expect_err("public npm must not stand in");
        assert!(matches!(error, ModulesError::NpmRegistryUnsupported));
        assert_eq!(transport.requests(), [] as [Url; 0]);
    }

    /// Resolve `demo@1.0.0` from the two given response bodies.
    fn resolve_bodies(metadata: Vec<u8>, tarball: Vec<u8>) -> Result<(), ModulesError> {
        let transport = FixtureTransport::new(vec![
            response("https://registry.npmjs.org/demo/1.0.0", metadata),
            response("https://registry.npmjs.org/demo/-/demo-1.0.0.tgz", tarball),
        ]);
        let temp = tempfile::tempdir().expect("temp cache");
        resolve_public(
            temp.path(),
            &Source::Npm {
                package: "demo".to_owned(),
                version: Some("1.0.0".to_owned()),
                registry: None,
            },
            &transport,
        )
        .map(drop)
    }

    #[trace("FR-187-CON-3")]
    #[test]
    fn metadata_body_at_the_limit_is_accepted() {
        let mut metadata = version_metadata("1.0.0");
        metadata.resize(16 * 1024 * 1024, b' ');
        resolve_bodies(
            metadata,
            archive(&[("package/manifest.yaml", b"id: demo\n")]),
        )
        .expect("16 MiB of metadata is within the bound");
    }

    #[trace("FR-187-CON-4")]
    #[test]
    fn compressed_tarball_at_the_limit_is_accepted() {
        // Bytes after the gzip stream count toward the compressed size.
        let mut tarball = archive(&[("package/manifest.yaml", b"id: demo\n")]);
        tarball.resize(64 * 1024 * 1024, 0);
        resolve_bodies(version_metadata("1.0.0"), tarball)
            .expect("64 MiB compressed is within the bound");
    }

    #[trace("FR-187-CON-5")]
    #[test]
    fn extracted_bytes_at_the_limit_are_accepted() {
        let size: u64 = 512 * 1024 * 1024;
        let mut header = tar::Header::new_gnu();
        header.set_size(size);
        header.set_mode(0o644);
        header.set_cksum();
        let mut tarball = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
        tarball
            .append_data(
                &mut header,
                "package/full.bin",
                std::io::Read::take(std::io::repeat(0), size),
            )
            .expect("append a full-size file");
        let bytes = tarball
            .into_inner()
            .expect("finish tar")
            .finish()
            .expect("finish gzip");
        let temp = tempfile::tempdir().expect("temp extraction");
        extract_package(&bytes, temp.path()).expect("512 MiB is within the bound");
        assert_eq!(
            fs::metadata(temp.path().join("full.bin"))
                .expect("extracted file")
                .len(),
            size
        );
    }

    #[trace("FR-187-CON-6")]
    #[test]
    fn archive_entry_count_at_the_limit_is_accepted() {
        let mut tarball = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
        for index in 0..10_000 {
            let mut header = tar::Header::new_gnu();
            header.set_size(0);
            header.set_mode(0o644);
            header.set_cksum();
            tarball
                .append_data(
                    &mut header,
                    format!("package/file-{index}"),
                    Cursor::new([]),
                )
                .expect("append empty file");
        }
        let bytes = tarball
            .into_inner()
            .expect("finish tar")
            .finish()
            .expect("finish gzip");
        let temp = tempfile::tempdir().expect("temp extraction");
        extract_package(&bytes, temp.path()).expect("10,000 entries are within the bound");
    }

    #[trace("FR-187-AC-6", "FR-187-CON-3")]
    #[test]
    fn metadata_body_over_limit_is_rejected() {
        let transport = FixtureTransport::new(vec![response(
            "https://registry.npmjs.org/demo/1.0.0",
            vec![b'x'; 16 * 1024 * 1024 + 1],
        )]);
        let temp = tempfile::tempdir().expect("temp cache");
        let error = resolve_public(
            temp.path(),
            &Source::Npm {
                package: "demo".to_owned(),
                version: Some("1.0.0".to_owned()),
                registry: None,
            },
            &transport,
        )
        .expect_err("oversized metadata must be refused");
        assert!(matches!(error, ModulesError::ResourceBoundExceeded { .. }));
    }

    #[trace("FR-187-AC-7", "FR-187-CON-4")]
    #[test]
    fn compressed_tarball_over_limit_is_rejected() {
        let tarball = "https://registry.npmjs.org/demo/-/demo-1.0.0.tgz";
        let transport = FixtureTransport::new(vec![
            response(
                "https://registry.npmjs.org/demo/1.0.0",
                version_metadata("1.0.0"),
            ),
            response(tarball, vec![b'x'; 64 * 1024 * 1024 + 1]),
        ]);
        let temp = tempfile::tempdir().expect("temp cache");
        let error = resolve_public(
            temp.path(),
            &Source::Npm {
                package: "demo".to_owned(),
                version: Some("1.0.0".to_owned()),
                registry: None,
            },
            &transport,
        )
        .expect_err("oversized tarball must be refused");
        assert!(matches!(error, ModulesError::ResourceBoundExceeded { .. }));
    }

    #[trace("FR-187-AC-8", "FR-187-CON-5")]
    #[test]
    fn declared_extracted_bytes_over_limit_are_rejected_before_copy() {
        let temp = tempfile::tempdir().expect("temp extraction");
        let path = Path::new("oversized.bin");
        let bytes = raw_tarball("package/oversized.bin", 512 * 1024 * 1024 + 1, &[]);
        let error = extract_package(&bytes, temp.path()).expect_err("size bound");
        assert!(
            matches!(error, ModulesError::ResourceBoundExceeded { .. }),
            "{error:?}"
        );
        assert!(!temp.path().join(path).exists());
    }

    #[trace("FR-187-AC-9", "FR-187-CON-6")]
    #[test]
    fn archive_entry_count_over_limit_is_rejected() {
        let encoder = GzEncoder::new(Vec::new(), Compression::fast());
        let mut tarball = tar::Builder::new(encoder);
        for index in 0..=10_000 {
            let mut header = tar::Header::new_gnu();
            header.set_size(0);
            header.set_mode(0o644);
            header.set_cksum();
            tarball
                .append_data(
                    &mut header,
                    format!("package/file-{index}"),
                    Cursor::new([]),
                )
                .expect("append empty file");
        }
        let bytes = tarball
            .into_inner()
            .expect("finish tar")
            .finish()
            .expect("finish gzip");
        let temp = tempfile::tempdir().expect("temp extraction");
        let error = extract_package(&bytes, temp.path()).expect_err("entry count bound");
        assert!(matches!(error, ModulesError::ResourceBoundExceeded { .. }));
    }

    #[trace("FR-187-AC-10")]
    #[test]
    fn archive_path_that_escapes_package_root_is_rejected() {
        let temp = tempfile::tempdir().expect("temp extraction");
        let bytes = raw_tarball("package/../../outside", 6, b"unsafe");
        assert!(extract_package(&bytes, temp.path()).is_err());
        assert!(
            !temp
                .path()
                .parent()
                .expect("parent")
                .join("outside")
                .exists()
        );
    }

    #[trace("FR-187-AC-11")]
    #[test]
    fn package_script_is_only_extracted_and_never_executed() {
        let temp = tempfile::tempdir().expect("temp extraction");
        let bytes = archive(&[(
            "package/package.json",
            br#"{"scripts":{"install":"touch marker"}}"#,
        )]);
        extract_package(&bytes, temp.path()).expect("archive extraction");
        assert!(!temp.path().join("marker").exists());
    }

    #[trace("FR-187-AC-13")]
    #[test]
    fn timed_out_transport_error_keeps_timeout_code() {
        let error = map_body_read_error(&std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "fixture timeout",
        ));
        assert!(matches!(error, ModulesError::NpmTimeout));
    }

    #[trace("FR-187-AC-3")]
    #[test]
    fn metadata_urls_encode_scoped_package_as_one_segment() {
        let url = metadata_url(&public(), "@agent-ix/spec-objects-security", Some("0.13.0"))
            .expect("registry metadata URL");
        assert_eq!(
            url.as_str(),
            "https://registry.npmjs.org/@agent-ix%2Fspec-objects-security/0.13.0"
        );
    }

    #[trace("FR-187-AC-5")]
    #[test]
    fn response_origin_accepts_only_public_https_registry() {
        assert!(public().covers(&Url::parse("https://registry.npmjs.org/a").expect("URL")));
        for invalid in [
            "http://registry.npmjs.org/a",
            "https://example.org/a",
            "https://registry.npmjs.org:444/a",
            "https://user@registry.npmjs.org/a",
        ] {
            assert!(
                !public().covers(&Url::parse(invalid).expect("URL")),
                "unexpectedly accepted {invalid}"
            );
        }
    }

    #[trace("FR-187-AC-10")]
    #[test]
    fn package_path_rejects_traversal_and_symlink_target_separators() {
        for invalid in [
            "../outside",
            "package/../outside",
            "package/dir/../../outside",
            "package\\outside",
            "/package/outside",
            "other/manifest.yaml",
        ] {
            assert!(
                package_relative_path(Path::new(invalid)).is_err(),
                "{invalid}"
            );
        }
        assert_eq!(
            package_relative_path(Path::new("package/manifest.yaml")).expect("safe path"),
            PathBuf::from("manifest.yaml")
        );
    }
}
