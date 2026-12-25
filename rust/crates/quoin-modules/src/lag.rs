// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Detecting installed default modules that lag the CLI's pins (FR-212).
//!
//! Lazy reconcile skips a module that is already installed, so a module
//! installed by an older CLI keeps its old release. This compares the release
//! each installed module was requested at with the release the manifest pins.

use ix_trace_rs::implements;
use semver::Version;

use crate::ids::{CommitSha, ModuleName};
use crate::manifest::MarketplaceManifest;
use crate::registry::ModuleRegistry;

/// How an installed module fails to be at its pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LagKind {
    /// The installed ref is a release lower than the pin, or one that the pinned
    /// commit contains.
    Older,
    /// The installed ref is absent or not a semantic version, and differs from
    /// the pin, so the two cannot be ordered.
    Incomparable,
    /// The pin is a commit id and nothing says that the installed ref is older.
    /// The install may be newer, or a choice of a person, so reconcile leaves it.
    CommitPin,
    /// The module comes from another source than the default one, so a person
    /// installed it, and reconcile leaves it.
    OtherSource,
    /// The installed release is newer than the release pin. No warning is due,
    /// and reconcile leaves it.
    Newer,
}

impl LagKind {
    /// Whether `quoin module ensure-defaults` moves such a module to its pin.
    #[must_use]
    #[implements("FR-212-AC-15", "FR-212-AC-17", "FR-212-AC-18")]
    pub const fn is_replaced(self) -> bool {
        match self {
            Self::Older | Self::Incomparable => true,
            Self::CommitPin | Self::OtherSource | Self::Newer => false,
        }
    }
}

/// One installed module that is not at its pin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleLag {
    /// The module's name.
    pub name: ModuleName,
    /// The ref the install registry records, if any.
    pub installed_ref: Option<String>,
    /// The ref the manifest pins.
    pub pinned_ref: String,
    /// Whether the installed ref is older or cannot be compared.
    pub kind: LagKind,
}

/// Parse a release tag such as `v0.27.0`; `None` for a branch or other ref.
pub(crate) fn release(tag: &str) -> Option<Version> {
    Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()
}

/// Every enabled manifest entry that is installed at a release other than, and
/// not newer than, its pin.
///
/// A module that is not installed, or whose pin is neither a semantic version nor
/// a commit id, is not reported.
#[must_use]
#[implements("FR-212-AC-15", "FR-212-AC-17", "FR-212-AC-18")]
pub fn lagging_modules(
    manifest: &MarketplaceManifest,
    registry: &ModuleRegistry,
) -> Vec<ModuleLag> {
    off_pin(manifest, registry)
        .filter_map(|(lag, past_pin)| (!past_pin).then_some(lag))
        .collect()
}

/// Every enabled manifest entry that is installed off its pin and that
/// [`lagging_modules`] leaves out: at a newer release than a release pin, or from
/// another source at the pinned ref or a newer release.
#[must_use]
#[implements("FR-212-AC-20")]
pub fn modules_past_pin(
    manifest: &MarketplaceManifest,
    registry: &ModuleRegistry,
) -> Vec<ModuleLag> {
    off_pin(manifest, registry)
        .filter_map(|(lag, past_pin)| past_pin.then_some(lag))
        .collect()
}

/// Each installed default module that is not at its pin, and whether its ref is
/// at the pin or newer.
fn off_pin<'a>(
    manifest: &'a MarketplaceManifest,
    registry: &'a ModuleRegistry,
) -> impl Iterator<Item = (ModuleLag, bool)> + 'a {
    manifest.enabled_entries().filter_map(|entry| {
        let pinned_ref = entry.source.requested_ref()?;
        let module = registry.find(&entry.name)?;
        let same_place = module.source.is_same_place(&entry.source);
        let installed_ref = module.r#ref.clone();
        let installed = installed_ref.as_deref().and_then(release);
        let (kind, past_pin) = if CommitSha::new(pinned_ref).is_ok() {
            if installed_ref.as_deref() == Some(pinned_ref) {
                (None, true)
            } else {
                let follows = entry.follows_release.as_deref().and_then(release);
                match (installed, follows) {
                    (Some(installed), Some(follows)) if installed <= follows => {
                        (Some(LagKind::Older), false)
                    }
                    _ => (Some(LagKind::CommitPin), false),
                }
            }
        } else {
            let pinned = release(pinned_ref)?;
            match installed {
                Some(installed) if installed > pinned => (Some(LagKind::Newer), true),
                Some(installed) if installed == pinned => (None, true),
                Some(_) => (Some(LagKind::Older), false),
                None => (Some(LagKind::Incomparable), false),
            }
        };
        // At the pin, the module of the entry's source is as it should be.
        let kind = if same_place {
            kind?
        } else {
            LagKind::OtherSource
        };
        let lag = ModuleLag {
            name: entry.name.clone(),
            installed_ref,
            pinned_ref: pinned_ref.to_owned(),
            kind,
        };
        Some((lag, past_pin))
    })
}

#[cfg(test)]
#[allow(clippy::panic, reason = "a panic is the failing-test signal")]
mod tests {
    use ix_trace_rs::trace;

    use super::{LagKind, lagging_modules, modules_past_pin};
    use crate::ids::CommitSha;
    use crate::manifest::MarketplaceManifest;
    use crate::registry::ModuleRegistry;

    fn manifest(pin: &str) -> MarketplaceManifest {
        MarketplaceManifest::from_yaml(&format!(
            "schemaVersion: 1\nentries:\n  - name: iso\n    source:\n      type: git-subdir\n      url: agent-ix/spec-artifacts-iso\n      path: spec_artifacts_iso\n      ref: {pin}\n"
        ))
        .unwrap_or_else(|e| panic!("fixture manifest is valid: {e}"))
    }

    fn registry(installed_ref: Option<&str>) -> ModuleRegistry {
        let reference = installed_ref.map_or(String::new(), |r| format!(", \"ref\": \"{r}\""));
        serde_json::from_str(&format!(
            "{{\"schemaVersion\":1,\"plugins\":[{{\"name\":\"iso\",\"source\":{{\"type\":\"git-subdir\",\"url\":\"agent-ix/spec-artifacts-iso\",\"path\":\"spec_artifacts_iso\"}},\"resolvedPath\":\"/c\",\"targetPath\":\"/t\",\"installedAt\":\"2026-01-01T00:00:00Z\"{reference}}}]}}"
        ))
        .unwrap_or_else(|e| panic!("fixture registry is valid: {e}"))
    }

    #[test]
    #[trace("FR-212-AC-1")]
    fn an_older_installed_release_is_reported_with_both_refs() {
        let lags = lagging_modules(&manifest("v0.27.0"), &registry(Some("v0.26.1")));
        let [lag] = lags.as_slice() else {
            panic!("expected exactly one lag, got {lags:?}");
        };
        assert_eq!(lag.name.as_str(), "iso");
        assert_eq!(lag.installed_ref.as_deref(), Some("v0.26.1"));
        assert_eq!(lag.pinned_ref, "v0.27.0");
        assert_eq!(lag.kind, LagKind::Older);
    }

    #[test]
    #[trace("FR-212-AC-2")]
    fn an_installed_release_at_or_above_the_pin_is_not_reported() {
        let manifest = manifest("v0.27.0");
        assert_eq!(
            lagging_modules(&manifest, &registry(Some("v0.27.0"))),
            [] as [crate::lag::ModuleLag; 0]
        );
        assert_eq!(
            lagging_modules(&manifest, &registry(Some("v0.28.0"))),
            [] as [crate::lag::ModuleLag; 0]
        );
    }

    #[test]
    #[trace("FR-212-AC-3")]
    fn a_branch_or_missing_installed_ref_is_incomparable_and_reported() {
        let manifest = manifest("v0.27.0");
        for installed in [Some("main"), None] {
            let lags = lagging_modules(&manifest, &registry(installed));
            let [lag] = lags.as_slice() else {
                panic!("expected exactly one lag for {installed:?}, got {lags:?}");
            };
            assert_eq!(lag.kind, LagKind::Incomparable);
            assert_eq!(lag.installed_ref.as_deref(), installed);
            assert_eq!(lag.pinned_ref, "v0.27.0");
        }
    }

    #[test]
    #[trace("FR-212-AC-15")]
    fn a_commit_pin_reports_every_other_installed_ref() {
        let pin = "a".repeat(40);
        let other = "b".repeat(40);
        for installed in [Some("v9.0.0"), Some(other.as_str()), Some("main"), None] {
            let lags = lagging_modules(&manifest(&pin), &registry(installed));
            let [lag] = lags.as_slice() else {
                panic!("expected exactly one lag for {installed:?}, got {lags:?}");
            };
            assert_eq!(lag.kind, LagKind::CommitPin);
            assert_eq!(lag.installed_ref.as_deref(), installed);
            assert_eq!(lag.pinned_ref, pin);
        }
        assert_eq!(
            lagging_modules(&manifest(&pin), &registry(Some(&pin))),
            [] as [crate::lag::ModuleLag; 0]
        );
    }

    #[test]
    #[trace("FR-212-AC-17")]
    fn a_release_that_the_pinned_commit_contains_is_older() {
        let pin = "a".repeat(40);
        let mut manifest = manifest(&pin);
        manifest
            .entries
            .iter_mut()
            .for_each(|entry| entry.follows_release = Some("v0.27.0".to_owned()));
        for (installed, kind) in [
            (Some("v0.9.0"), LagKind::Older),
            (Some("v0.27.0"), LagKind::Older),
            (Some("v0.27.1"), LagKind::CommitPin),
            (Some("main"), LagKind::CommitPin),
            (None, LagKind::CommitPin),
        ] {
            let lags = lagging_modules(&manifest, &registry(installed));
            let kinds: Vec<_> = lags.iter().map(|lag| lag.kind).collect();
            assert_eq!(kinds, [kind], "{installed:?}");
        }
    }

    #[test]
    #[trace("FR-212-AC-18")]
    fn a_module_from_another_source_is_never_taken_for_an_older_default() {
        let others = [
            r#"{"type":"path","path":"/mine/iso"}"#,
            r#"{"type":"github","repo":"agent-ix/spec-artifacts-iso"}"#,
            r#"{"type":"git-subdir","url":"someone/spec-artifacts-iso","path":"spec_artifacts_iso"}"#,
            r#"{"type":"git-subdir","url":"agent-ix/spec-artifacts-iso","path":"mine"}"#,
        ];
        for pin in ["v0.27.0".to_owned(), "a".repeat(40)] {
            let mut manifest = manifest(&pin);
            if CommitSha::new(pin.as_str()).is_ok() {
                manifest
                    .entries
                    .iter_mut()
                    .for_each(|entry| entry.follows_release = Some("v0.27.0".to_owned()));
            }
            for source in others {
                let mut registry = registry(Some("v0.1.0"));
                for module in &mut registry.plugins {
                    module.source = serde_json::from_str(source)
                        .unwrap_or_else(|e| panic!("fixture source is valid: {e}"));
                }
                let lags = lagging_modules(&manifest, &registry);
                let kinds: Vec<_> = lags.iter().map(|lag| lag.kind).collect();
                assert_eq!(kinds, [LagKind::OtherSource], "{pin} {source}");
            }
        }
    }

    #[test]
    #[trace("FR-212-AC-20")]
    fn a_module_past_a_release_pin_is_listed_apart_from_the_lagging_ones() {
        let manifest = manifest("v0.27.0");
        let fork = r#"{"type":"github","repo":"someone/spec-artifacts-iso"}"#;
        for (installed, source, expected) in [
            ("v0.28.0", None, Some(LagKind::Newer)),
            ("v0.28.0", Some(fork), Some(LagKind::OtherSource)),
            ("v0.27.0", Some(fork), Some(LagKind::OtherSource)),
            ("v0.27.0", None, None),
            ("v0.26.0", None, None),
        ] {
            let mut registry = registry(Some(installed));
            if let Some(source) = source {
                for module in &mut registry.plugins {
                    module.source = serde_json::from_str(source)
                        .unwrap_or_else(|e| panic!("fixture source is valid: {e}"));
                }
            }
            let kinds: Vec<_> = modules_past_pin(&manifest, &registry)
                .iter()
                .map(|lag| lag.kind)
                .collect();
            assert_eq!(kinds.first().copied(), expected, "{installed} {source:?}");
            assert!(kinds.iter().all(|kind| !kind.is_replaced()), "{kinds:?}");
        }
    }

    #[test]
    #[trace("FR-212-AC-4")]
    fn a_missing_module_or_a_non_version_pin_is_not_reported() {
        assert_eq!(
            lagging_modules(&manifest("v0.27.0"), &ModuleRegistry::new()),
            [] as [crate::lag::ModuleLag; 0]
        );
        assert_eq!(
            lagging_modules(&manifest("main"), &registry(Some("v0.1.0"))),
            [] as [crate::lag::ModuleLag; 0]
        );
        assert_eq!(
            lagging_modules(&manifest("main"), &registry(None)),
            [] as [crate::lag::ModuleLag; 0]
        );
    }
}
