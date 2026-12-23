// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Whether the path in front of a Rust test's name leads to the file and the
//! modules that a test function is in.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ix_trace_rs::implements;

use super::lexer::Lexed;
use super::markers::{pattern, rust_modules};
use crate::source::normal;

/// The most modules that a declared path holds, and the most places that one
/// file has. They end files that declare each other.
const MOST_MODULES: usize = 24;
const MOST_PLACES: usize = 64;

/// How a file brings another one into the crate.
enum Form {
    /// `mod guard;`
    Beside(String),
    /// `#[path = "../common/mod.rs"] mod common;`
    At(String, String),
    /// `include!("guard.rs");`
    Included(String),
    /// `include!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/guard.rs"));`
    IncludedFromPackage(String),
}

struct Declaration {
    form: Form,
    /// The inline modules around it.
    modules: Vec<String>,
}

/// Where the modules of a file are: in this package, under these names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Place {
    package: Option<String>,
    is_test_target: bool,
    modules: Vec<String>,
}

/// The module paths of the repository's Rust files.
#[derive(Default)]
pub(super) struct RustPaths {
    places: HashMap<String, Vec<Place>>,
    /// The integration targets that a file is named for, with their package.
    targets: BTreeSet<(Option<String>, String)>,
}

pattern!(
    DECLARATION,
    r"(#\s*\[\s*path\s*=\s*)|\binclude!\s*[(\[{]\s*|\bmod\s+(?:r#)?(\w+)\s*;"
);
pattern!(FROM_PACKAGE, r"^concat!\s*\(\s*env!\s*\(\s*");
pattern!(MODULE, r"^(?:pub(?:\([^)]*\))?\s+)?mod\s+(?:r#)?(\w+)\s*;");

fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn stem_of(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.trim_end_matches(".rs")
}

/// The string literal that opens at `open`, and the end of it.
fn literal(source: &Lexed<'_>, open: usize) -> Option<(String, usize)> {
    let close = source.closing(open)?;
    let written = source.text.get(open + 1..close)?;
    source
        .text
        .get(open..)?
        .starts_with('"')
        .then(|| (written.to_owned(), close))
}

fn declarations(source: &Lexed<'_>) -> Vec<Declaration> {
    let mut found: Vec<(usize, Form)> = Vec::new();
    let mut placed = 0;
    for declaration in DECLARATION.captures_iter(&source.code) {
        let Some(whole) = declaration.get(0) else {
            continue;
        };
        let form = if let Some(name) = declaration.get(2) {
            // The module of the path attribute before it.
            if name.end() == placed {
                continue;
            }
            Some(Form::Beside(name.as_str().to_owned()))
        } else if declaration.get(1).is_some() {
            literal(source, whole.end()).and_then(|(target, close)| {
                let (name, end) = module_after(source, close)?;
                placed = end;
                Some(Form::At(target, name))
            })
        } else {
            included(source, whole.end())
        };
        found.extend(form.map(|form| (whole.start(), form)));
    }
    let modules = rust_modules(source, found.iter().map(|(at, _)| *at));
    let found = found.into_iter().zip(modules);
    found
        .map(|((_, form), modules)| Declaration { form, modules })
        .collect()
}

/// The file that an `include!` names. A path from another variable, such as
/// `OUT_DIR`, is not one of the repository.
fn included(source: &Lexed<'_>, at: usize) -> Option<Form> {
    let Some(start) = FROM_PACKAGE.find(source.code_from(at)) else {
        return literal(source, at).map(|(target, _)| Form::Included(target));
    };
    let (variable, close) = literal(source, at + start.end())?;
    // Past the `)` and the `,` behind the variable.
    let comma = source.next_code(source.next_code(close + 1) + 1);
    let (target, _) = literal(source, source.next_code(comma + 1))?;
    (variable == "CARGO_MANIFEST_DIR").then_some(Form::IncludedFromPackage(target))
}

/// The module under the attribute whose text ends at `close`, and where its
/// name ends.
fn module_after(source: &Lexed<'_>, close: usize) -> Option<(String, usize)> {
    let mut at = source.next_code(source.next_code(close + 1) + 1);
    while source.code_from(at).starts_with('#') {
        let bracket = at + source.code_from(at).find('[')?;
        at = source.next_code(source.closing(bracket)? + 1);
    }
    let name = MODULE.captures(source.code_from(at))?.get(1)?;
    Some((name.as_str().to_owned(), at + name.end()))
}

impl Declaration {
    /// The files that it can name, and the module that it gives them. A crate
    /// root and a `mod.rs` have their modules beside them, and any other file
    /// has them in a folder of its own name.
    fn targets(&self, by: &str, is_root: bool, package: &str) -> (Vec<String>, Option<&str>) {
        let folder = folder_of(by);
        let mut inner = vec![folder];
        if !is_root {
            inner.push(stem_of(by));
        }
        inner.extend(self.modules.iter().map(String::as_str));
        let inner = inner.join("/");
        let (paths, name) = match &self.form {
            Form::Beside(name) => (
                vec![
                    format!("{inner}/{name}.rs"),
                    format!("{inner}/{name}/mod.rs"),
                ],
                Some(name.as_str()),
            ),
            Form::At(target, name) if self.modules.is_empty() => {
                (vec![format!("{folder}/{target}")], Some(name.as_str()))
            }
            Form::At(target, name) => (vec![format!("{inner}/{target}")], Some(name.as_str())),
            Form::Included(target) => (vec![format!("{folder}/{target}")], None),
            Form::IncludedFromPackage(target) => (vec![format!("{package}/{target}")], None),
        };
        let paths = paths
            .iter()
            .filter_map(|path| normal(path.trim_start_matches('/')));
        (paths.collect(), name)
    }
}

/// The folder of the package that holds a file.
fn package_of<'p>(path: &'p str, packages: &BTreeMap<String, Option<String>>) -> &'p str {
    let mut folder = folder_of(path);
    while !packages.contains_key(folder) && !folder.is_empty() {
        folder = folder_of(folder);
    }
    folder
}

/// The place that a file's own path gives it.
fn place_of(path: &str, packages: &BTreeMap<String, Option<String>>) -> Place {
    let folder = package_of(path, packages);
    let inside = path.strip_prefix(folder).unwrap_or(path);
    let inside = inside.trim_start_matches('/').trim_end_matches(".rs");
    let mut modules: Vec<String> = inside.split('/').map(str::to_owned).collect();
    let root = modules.first().map_or("", String::as_str);
    let is_test_target = root == "tests";
    if modules.len() > 1 && matches!(root, "src" | "tests" | "benches" | "examples") {
        modules.remove(0);
    }
    if modules
        .last()
        .is_some_and(|last| matches!(last.as_str(), "lib" | "main" | "mod"))
    {
        modules.pop();
    }
    Place {
        package: packages.get(folder).cloned().flatten(),
        is_test_target,
        modules,
    }
}

/// A package or target name as a path writes it.
fn plain(name: &str) -> String {
    name.replace('-', "_")
}

/// Whether the file is a crate root, or a `mod.rs`, by its path.
fn is_root(path: &str) -> bool {
    let folder = folder_of(path);
    let folder = folder.rsplit('/').next().unwrap_or(folder);
    matches!(stem_of(path), "lib" | "main" | "mod")
        || matches!(folder, "tests" | "benches" | "examples" | "bin")
}

impl RustPaths {
    pub(super) fn new<'a>(
        files: impl Iterator<Item = (&'a str, &'a Lexed<'a>)>,
        packages: &BTreeMap<String, Option<String>>,
    ) -> Self {
        let mut declared: HashMap<&str, Vec<Declaration>> = HashMap::new();
        let mut places: HashMap<String, Vec<Place>> = HashMap::new();
        let mut targets = BTreeSet::new();
        for (path, source) in files {
            declared.insert(path, declarations(source));
            let place = place_of(path, packages);
            if let ([target], true, false) = (
                place.modules.as_slice(),
                place.is_test_target,
                path.ends_with("/mod.rs"),
            ) {
                targets.insert((place.package.clone(), plain(target)));
            }
            places.insert(path.to_owned(), vec![place]);
        }
        // A file that a path attribute names has its modules beside it.
        let mut roots: BTreeSet<String> = BTreeSet::new();
        for (path, declarations) in &declared {
            let named = declarations.iter();
            let named = named.filter(|declaration| matches!(declaration.form, Form::At(..)));
            roots.extend(named.flat_map(|named| named.targets(path, is_root(path), "").0));
        }
        let mut open: Vec<(String, Place)> = Vec::new();
        for (path, known) in &places {
            open.extend(known.iter().map(|place| (path.clone(), place.clone())));
        }
        while let Some((by, base)) = open.pop() {
            let is_root = is_root(&by) || roots.contains(&by);
            let package = package_of(&by, packages);
            for declaration in declared.get(by.as_str()).into_iter().flatten() {
                let (targets, name) = declaration.targets(&by, is_root, package);
                let mut place = base.clone();
                place.modules.extend(declaration.modules.iter().cloned());
                place.modules.extend(name.map(str::to_owned));
                for target in targets {
                    let Some(known) = places.get_mut(&target) else {
                        continue;
                    };
                    let is_full = place.modules.len() > MOST_MODULES || known.len() >= MOST_PLACES;
                    if !is_full && !known.contains(&place) {
                        known.push(place.clone());
                        open.push((target, place.clone()));
                    }
                }
            }
        }
        Self { places, targets }
    }

    /// Whether `named`, the path in front of a test's name, leads to `modules`
    /// in the file at `path`.
    #[implements("FR-032-AC-45")]
    pub(super) fn leads_to(&self, named: &[&str], path: &str, modules: &[String]) -> bool {
        // nextest names a binary `press::bin/line`.
        let named: Vec<&str> = named.iter().flat_map(|part| part.split('/')).collect();
        let mut places = self.places.get(path).into_iter().flatten();
        places.any(|place| place.is_named(&named, modules, &self.targets))
    }
}

impl Place {
    /// The package and the target stand before the modules.
    fn is_named(
        &self,
        named: &[&str],
        modules: &[String],
        targets: &BTreeSet<(Option<String>, String)>,
    ) -> bool {
        let own: Vec<&String> = self.modules.iter().chain(modules).collect();
        let pairs = named.iter().rev().zip(own.iter().rev());
        let same = pairs
            .take_while(|(named, own)| **named == own.as_str())
            .count();
        let left = own.len() - same;
        let front = named.get(..named.len() - same).unwrap_or_default();
        let Some((package, target)) = front.split_first() else {
            return true;
        };
        let known = self.package.as_deref();
        known.is_some_and(|known| plain(known) == plain(package))
            && match target {
                [] | ["bench" | "example"] | ["bin", _] => left == 0,
                // The manifest can name an integration target unlike its file.
                [target] if self.is_test_target => {
                    left <= 1 && !targets.contains(&(self.package.clone(), plain(target)))
                }
                _ => false,
            }
    }
}
