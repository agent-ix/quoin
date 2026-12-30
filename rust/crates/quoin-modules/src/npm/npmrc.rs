// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which npm registry serves a scope, read from the user's `.npmrc` (FR-187).
//!
//! Only two of npm's settings are read: `@scope:registry=<url>` and
//! `//host/path/:_authToken=<token>`. A project's `.npmrc` is never read, because
//! a cloned repository could then choose where modules come from.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

use url::Url;

use crate::error::ModulesError;

const PUBLIC_REGISTRY: &str = "https://registry.npmjs.org/";

/// The registries that the user set for their own npm scopes.
///
/// A scope that isn't set is served by the public npm registry.
#[derive(Debug, Clone, Default)]
pub struct NpmRegistries {
    scopes: BTreeMap<String, String>,
    tokens: BTreeMap<String, Token>,
}

/// An access token. Its `Debug` form never shows the value.
#[derive(Clone)]
struct Token(String);

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(..)")
    }
}

/// One registry, and the token for it when the user has one.
#[derive(Debug, Clone)]
pub(crate) struct NpmRegistry {
    base: Url,
    token: Option<Token>,
}

impl NpmRegistries {
    /// Read the user's npm settings: `$NPM_CONFIG_USERCONFIG`, or `~/.npmrc`.
    ///
    /// A file that is missing or can't be read sets nothing.
    #[must_use]
    pub fn from_user_config() -> Self {
        let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        let path = var("NPM_CONFIG_USERCONFIG")
            .or_else(|| var("npm_config_userconfig"))
            .map(PathBuf::from)
            .or_else(|| std::env::home_dir().map(|home| home.join(".npmrc")));
        path.and_then(|path| std::fs::read_to_string(path).ok())
            .map_or_else(Self::default, |text| Self::parse(&text, var))
    }

    /// Read the text of a `.npmrc`, taking `${NAME}` from `var`.
    fn parse(text: &str, var: impl Fn(&str) -> Option<String>) -> Self {
        let mut found = Self::default();
        for line in text.lines().map(str::trim) {
            if line.starts_with(['#', ';']) {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim().trim_matches(['"', '\'']));
            // A value whose variable isn't set is kept out of a request. For a
            // registry it stays as written, so that it is refused as an address
            // and the scope doesn't fall back to public npm.
            let expanded = expand(value, &var);
            if let Some(scope) = key
                .strip_suffix(":registry")
                .filter(|key| key.starts_with('@'))
            {
                let registry = expanded.unwrap_or_else(|| value.to_owned());
                found.scopes.insert(scope.to_owned(), registry);
            } else if let Some(place) = key
                .strip_suffix(":_authToken")
                .filter(|key| key.starts_with("//"))
                && let Some(token) = expanded.filter(|token| !token.is_empty())
            {
                let place = format!("{}/", place.trim_end_matches('/'));
                found.tokens.insert(place, Token(token));
            }
        }
        found
    }

    #[cfg(test)]
    pub(crate) fn parse_for_test(text: &str) -> Self {
        Self::parse(text, |_| None)
    }

    /// The registry that serves `package`.
    ///
    /// # Errors
    ///
    /// [`ModulesError::NpmRegistryUnsupported`] when the user's setting isn't a
    /// plain `https` address.
    pub(crate) fn for_package(&self, package: &str) -> Result<NpmRegistry, ModulesError> {
        let Some(address) = package
            .split_once('/')
            .and_then(|(scope, _)| self.scopes.get(scope))
        else {
            return Ok(NpmRegistry {
                base: parse_base(PUBLIC_REGISTRY)?,
                token: None,
            });
        };
        let base = parse_base(address)?;
        let token = self.token_for(&base);
        Ok(NpmRegistry { base, token })
    }

    /// The token whose place is `base` or the nearest folder above it, as in npm.
    fn token_for(&self, base: &Url) -> Option<Token> {
        let address = base.as_str().strip_prefix("https:")?;
        self.tokens
            .iter()
            .filter(|(place, _)| address.starts_with(place.as_str()))
            .max_by_key(|(place, _)| place.len())
            .map(|(_, token)| token.clone())
    }
}

impl NpmRegistry {
    /// The registry's address, which ends in a slash.
    pub(crate) fn base(&self) -> &Url {
        &self.base
    }

    /// Whether this is the public npm registry.
    pub(crate) fn is_public(&self) -> bool {
        self.base.as_str() == PUBLIC_REGISTRY
    }

    /// The token to send to this registry, and nowhere else.
    pub(crate) fn token(&self) -> Option<&str> {
        self.token.as_ref().map(|token| token.0.as_str())
    }

    /// Whether `url` is inside this registry: the same origin, under its path.
    /// Registries of different owners can share a host.
    pub(crate) fn covers(&self, url: &Url) -> bool {
        url.origin() == self.base.origin()
            && url.path().starts_with(self.base.path())
            && url.username().is_empty()
            && url.password().is_none()
    }
}

fn parse_base(address: &str) -> Result<Url, ModulesError> {
    Url::parse(&format!("{}/", address.trim_end_matches('/')))
        .ok()
        .filter(|url| {
            url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
        })
        .ok_or(ModulesError::NpmRegistryUnsupported)
}

/// Replace each `${NAME}`, or return `None` when one isn't set.
fn expand(value: &str, var: &impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut expanded = String::new();
    let mut rest = value;
    while let Some((before, after)) = rest.split_once("${") {
        let (name, tail) = after.split_once('}')?;
        expanded.push_str(before);
        expanded.push_str(&var(name)?);
        rest = tail;
    }
    expanded.push_str(rest);
    Some(expanded)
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
    use ix_trace_rs::trace;

    use super::*;

    fn parse(text: &str) -> NpmRegistries {
        NpmRegistries::parse(text, |name| {
            (name == "MY_TOKEN").then(|| "from-env".to_owned())
        })
    }

    fn url(text: &str) -> Url {
        Url::parse(text).expect("URL")
    }

    #[trace("FR-187-AC-14", "FR-187-AC-15")]
    #[test]
    fn a_scope_uses_its_own_registry_and_every_other_package_uses_public_npm() {
        let registries = parse(
            "; mine\n@acme-internal:registry = \"https://npm.example.org/acme/private\"\n\
             registry=https://mirror.example.org/\n",
        );
        let own = registries.for_package("@acme-internal/a").expect("own");
        assert_eq!(own.base().as_str(), "https://npm.example.org/acme/private/");
        assert!(!own.is_public());
        for package in ["@acme/a", "@acme-internal-b/a", "plain"] {
            assert!(registries.for_package(package).expect(package).is_public());
        }
    }

    #[trace("FR-187-AC-16")]
    #[test]
    fn a_token_goes_only_to_the_registry_it_is_set_for() {
        let registries = parse(
            "@a:registry=https://npm.example.org/a/\n\
             @b:registry=https://npm.example.org/b/\n\
             @c:registry=https://npm.example.org/a/c/\n\
             @d:registry=https://npm.example.org/d/\n\
             //npm.example.org/a/:_authToken=${MY_TOKEN}\n\
             //npm.example.org/a/c:_authToken=nearest\n\
             //npm.example.org/d/:_authToken=${UNSET}\n",
        );
        let token = |package: &str| {
            let registry = registries.for_package(package).expect(package);
            registry.token().map(str::to_owned)
        };
        assert_eq!(token("@a/x").as_deref(), Some("from-env"));
        assert_eq!(token("@b/x"), None);
        assert_eq!(token("@c/x").as_deref(), Some("nearest"));
        assert_eq!(token("@d/x"), None, "an unset variable is never sent");
        assert_eq!(token("plain"), None);
        assert!(!format!("{registries:?}").contains("nearest"));
    }

    #[trace("FR-187-AC-17")]
    #[test]
    fn a_bad_address_is_refused_and_never_falls_back_to_public_npm() {
        for address in [
            "http://npm.example.org/",
            "https://user:secret@npm.example.org/",
            "https://npm.example.org/?a=b",
            "${UNSET}",
            "not an address",
            "",
        ] {
            let error = parse(&format!("@a:registry={address}"))
                .for_package("@a/x")
                .expect_err(address);
            assert!(matches!(error, ModulesError::NpmRegistryUnsupported));
        }
    }

    #[trace("FR-187-CON-1", "FR-187-CON-2")]
    #[test]
    fn a_registry_covers_only_addresses_under_its_own_path() {
        let registry = parse("@a:registry=https://npm.example.org/a/npm")
            .for_package("@a/x")
            .expect("registry");
        assert!(registry.covers(&url("https://npm.example.org/a/npm/@a/x/-/x-1.0.0.tgz")));
        for outside in [
            "http://npm.example.org/a/npm/x",
            "https://npm.example.org:444/a/npm/x",
            "https://npm.example.org/a/npm-other/x",
            "https://npm.example.org/a/npm/../../b/npm/x",
            "https://npm.example.org/a/npm/%2e%2e/%2e%2e/b/npm/x",
            "https://user@npm.example.org/a/npm/x",
            "https://registry.npmjs.org/x",
        ] {
            assert!(!registry.covers(&url(outside)), "{outside}");
        }
    }
}
