// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The stand-ins of Python's `unittest.mock`, pytest-mock and `monkeypatch`
//! (FR-032). The general call pattern knows only a call on a type, so it sees
//! none of `MagicMock()`, `patch("a.b")` or `monkeypatch.setattr(…)`.

use std::collections::BTreeSet;

use ix_trace_rs::implements;

use super::lexer::Lexed;
use super::markers::pattern;

// A dotted name followed by `(`.
pattern!(PYTHON_CALL, r"[A-Za-z_]\w*(?:\s*\.\s*[A-Za-z_]\w*)*\s*\(");
// The imported names are on one line, continued by a backslash, or in
// parentheses over several lines.
pattern!(
    PATCH_IMPORT,
    r"(?m)^[ \t]*from[ \t]+(?:unittest\.)?mock[ \t]+import\b(?:[ \t]*\([^)]*|(?:[^\n]|\\\r?\n)*)\bpatch\b"
);
pattern!(
    PATCH_CONTEXT,
    r"\bmonkeypatch\s*\.\s*context\s*\(\s*\)\s*as\s+(\w+)"
);
pattern!(SPEC, r"\bspec(?:_set)?\s*=\s*([A-Za-z_][\w.]*)");

/// The classes and the factory of `unittest.mock` that make a stand-in.
const CONSTRUCTORS: [&str; 7] = [
    "Mock",
    "MagicMock",
    "AsyncMock",
    "PropertyMock",
    "NonCallableMock",
    "NonCallableMagicMock",
    "create_autospec",
];

/// The methods of `monkeypatch` that replace something.
const REPLACERS: [&str; 4] = ["setattr", "setitem", "delattr", "delitem"];

/// What a call replaces or makes.
enum Form<'a> {
    Construct(&'a str),
    Patch(&'a str),
    Replace(&'a str),
    Stub,
}

/// Each Python stand-in in the code of `source`, with its offset, in order.
#[implements("FR-032-AC-64")]
pub(super) fn stand_ins(source: &Lexed<'_>) -> Vec<(usize, String)> {
    let imports_patch = PATCH_IMPORT.is_match(&source.code);
    let mut monkeypatches = BTreeSet::from(["monkeypatch"]);
    let contexts = PATCH_CONTEXT.captures_iter(&source.code);
    monkeypatches.extend(contexts.filter_map(|found| Some(found.get(1)?.as_str())));
    PYTHON_CALL
        .find_iter(&source.code)
        .filter_map(|call| {
            let at = call.start();
            if is_member_or_definition(source.code.get(..at)?) {
                return None;
            }
            let chain: Vec<&str> = call
                .as_str()
                .trim_end_matches('(')
                .split('.')
                .map(str::trim)
                .collect();
            let form = form_of(&chain, imports_patch, &monkeypatches)?;
            Some((at, name_of(source, &form, call.end() - 1)))
        })
        .collect()
}

/// Whether the name after `before` is a member of an expression, as in
/// `client().patch`, or is being defined.
fn is_member_or_definition(before: &str) -> bool {
    let before = before.trim_end();
    let word = before.rsplit(|c: char| !c.is_alphanumeric() && c != '_');
    before.ends_with('.') || matches!(word.into_iter().next(), Some("def" | "class"))
}

fn form_of<'a>(
    chain: &[&'a str],
    imports_patch: bool,
    monkeypatches: &BTreeSet<&str>,
) -> Option<Form<'a>> {
    if let [object, method] = chain
        && monkeypatches.contains(object)
    {
        return REPLACERS.contains(method).then_some(Form::Replace(method));
    }
    let (rest, is_qualified, is_mocker) = match chain {
        ["unittest", "mock", rest @ ..] | ["mock", rest @ ..] if !rest.is_empty() => {
            (rest, true, false)
        }
        [first, rest @ ..] if first.ends_with("mocker") && !rest.is_empty() => (rest, true, true),
        _ => (chain, false, false),
    };
    let may_patch = is_qualified || imports_patch;
    match rest {
        [name] if CONSTRUCTORS.contains(name) => Some(Form::Construct(name)),
        ["patch"] if may_patch => Some(Form::Patch("patch")),
        ["patch", "object"] if may_patch => Some(Form::Patch("patch.object")),
        ["patch", "dict"] if may_patch => Some(Form::Patch("patch.dict")),
        ["patch", "multiple"] if may_patch => Some(Form::Patch("patch.multiple")),
        ["stub"] if is_mocker => Some(Form::Stub),
        _ => None,
    }
}

/// What the call at `open` replaces, or else the form of the call.
fn name_of(source: &Lexed<'_>, form: &Form<'_>, open: usize) -> String {
    let arguments = source.text.get(open + 1..).unwrap_or("");
    let first = argument(arguments);
    let second = first
        .as_ref()
        .and_then(|(_, rest)| rest.trim_start().strip_prefix(','))
        .and_then(argument);
    let target = first.map(|(value, _)| value);
    let joined = |second: Option<(Argument<'_>, &str)>| {
        let target = target.as_ref().map(Argument::value)?;
        match second {
            Some((Argument::Text(member), _)) => Some(format!("{target}.{member}")),
            _ => Some(target.to_owned()),
        }
    };
    match *form {
        Form::Construct("create_autospec") => target.as_ref().map_or_else(
            || "create_autospec".to_owned(),
            |spec| format!("create_autospec.{}", spec.value()),
        ),
        Form::Construct(name) => {
            let end = source.closing(open).unwrap_or(open);
            let inside = source.code.get(open..end).unwrap_or("");
            let spec = SPEC.captures(inside).and_then(|found| found.get(1));
            spec.map_or_else(
                || name.to_owned(),
                |spec| format!("{name}.{}", spec.as_str()),
            )
        }
        Form::Patch("patch.object") => joined(second).unwrap_or_else(|| "patch.object".to_owned()),
        Form::Patch(form) => {
            target.map_or_else(|| form.to_owned(), |target| target.value().to_owned())
        }
        Form::Replace("setattr" | "delattr") => {
            // `setattr("a.b", value)` names its target in one string.
            let second = second.filter(|_| matches!(target, Some(Argument::Name(_))));
            joined(second).unwrap_or_else(|| "monkeypatch".to_owned())
        }
        Form::Replace(_) => target.map_or_else(
            || "monkeypatch".to_owned(),
            |target| target.value().to_owned(),
        ),
        Form::Stub => "mocker.stub".to_owned(),
    }
}

/// An argument as the source writes it: a string literal or a dotted name.
#[derive(Clone, Copy)]
enum Argument<'a> {
    Text(&'a str),
    Name(&'a str),
}

impl<'a> Argument<'a> {
    fn value(&self) -> &'a str {
        match *self {
            Self::Text(value) | Self::Name(value) => value,
        }
    }
}

/// The argument that `text` starts with, and what follows it. `None` for any
/// other expression.
fn argument(text: &str) -> Option<(Argument<'_>, &str)> {
    let text = text.trim_start();
    let unprefixed = text.trim_start_matches(['r', 'R', 'b', 'B', 'u', 'U', 'f', 'F']);
    if let Some(quote @ ('"' | '\'')) = unprefixed.chars().next() {
        let (value, rest) = unprefixed.get(1..)?.split_once(quote)?;
        return (!value.is_empty()).then_some((Argument::Text(value), rest));
    }
    let end = text
        .find(|c: char| !c.is_alphanumeric() && c != '_' && c != '.')
        .unwrap_or(text.len());
    let (name, rest) = text.split_at_checked(end)?;
    let ends = rest.trim_start().starts_with([',', ')']);
    (!name.is_empty() && ends).then_some((Argument::Name(name), rest))
}
