// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which test functions the results of a run are results of, and so which of
//! the results were inspected (FR-032-AC-35..37, 43..49).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use ix_trace_rs::implements;

use super::files::{Files, Named};
use super::lexer::Language;
use super::markers::Form;
use super::title::{Title, comparable, is_made_of};
use super::tools::{has_exempt_results, languages, own_name, test_entries};
use super::unread::Names;
use super::{Sources, StandIn, Test, examples::Examples};
use crate::error::EvidenceError;
use crate::source::EvidenceSource;
use crate::types::{RunEntry, RunRecord, UninspectedReason};

/// What the inspection can say about one result.
pub(super) struct Verdict<'a> {
    pub(super) entry: &'a RunEntry,
    pub(super) state: State,
}

pub(super) enum State {
    /// The test that ran was read; these are its stand-ins, each with its file.
    Inspected(Vec<(String, StandIn)>),
    NotInspected(UninspectedReason, Option<String>),
    /// The test was read, with these stand-ins, and its file, named first, has
    /// one on this line that no result places.
    Unplaced(String, u64, Vec<(String, StandIn)>),
    /// The run says that a result without a test function is none of one.
    Exempt,
}

/// The test functions of the repository, by what a result can share with them.
pub(super) struct Index<'a> {
    sources: &'a Sources,
    /// By function name, or by a title that the source shows in full.
    named: HashMap<(Language, &'a str), Vec<usize>>,
    /// By one word of a title with parts that only a run knows.
    worded: HashMap<Word<'a>, Vec<usize>>,
    /// Titles of which the source shows no word, by file.
    wordless: HashMap<&'a str, Vec<usize>>,
}

/// A word of a title, and on which side text that only a run knows touches it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Word<'a> {
    Whole(&'a str),
    /// `case${n}` in a name starts a word with `case`.
    Start(&'a str),
    End(&'a str),
}

fn is_letter(character: char) -> bool {
    character.is_alphanumeric()
}

/// The words of a title that a name made of it must hold.
fn words_of(title: &Title) -> Vec<Word<'_>> {
    let last = title.0.len().saturating_sub(1);
    let mut words = Vec::new();
    for (index, part) in title.0.iter().enumerate() {
        let mut at = 0;
        for text in part.split(|c: char| !is_letter(c)) {
            let is_open_before = at == 0 && index > 0;
            let is_open_after = at + text.len() == part.len() && index < last;
            match (is_open_before, is_open_after) {
                _ if text.is_empty() => {}
                (false, false) => words.push(Word::Whole(text)),
                (false, true) => words.push(Word::Start(text)),
                (true, false) => words.push(Word::End(text)),
                (true, true) => {}
            }
            let separator = part
                .get(at + text.len()..)
                .and_then(|rest| rest.chars().next());
            at += text.len() + separator.map_or(0, char::len_utf8);
        }
    }
    words
}

impl<'a> Index<'a> {
    pub(super) fn new(sources: &'a Sources) -> Self {
        let tests = &sources.tests;
        let mut index = Self {
            sources,
            named: HashMap::new(),
            worded: HashMap::new(),
            wordless: HashMap::new(),
        };
        let mut counts: HashMap<Word<'_>, usize> = HashMap::new();
        let mut open: Vec<(usize, Vec<Word<'_>>)> = Vec::new();
        for (number, test) in tests.iter().enumerate() {
            let (language, name) = match &test.marker.form {
                Form::Rust { .. } => (Language::Rust, Some(test.marker.symbol.as_str())),
                Form::Python { .. } => (Language::Python, Some(test.marker.symbol.as_str())),
                Form::Script { titles } => {
                    let Some(title) = titles.last() else { continue };
                    if title.known().is_none() {
                        let words = words_of(title);
                        for word in &words {
                            *counts.entry(*word).or_default() += 1;
                        }
                        open.push((number, words));
                    }
                    (Language::Script, title.known())
                }
            };
            if let Some(name) = name {
                index
                    .named
                    .entry((language, name))
                    .or_default()
                    .push(number);
            }
        }
        // The rarest word tells most: every title may hold `returns`.
        for (number, words) in open {
            let rarest = words.into_iter().min_by_key(|word| counts.get(word));
            let known = if let Some(word) = rarest {
                index.worded.entry(word).or_default()
            } else {
                let file = tests.get(number).map_or("", |test| test.path.as_str());
                index.wordless.entry(file).or_default()
            };
            known.push(number);
        }
        index
    }

    /// The tests to compare a result with: those that share its name or a word
    /// of its title, and those of `files` whose title the source does not show.
    #[implements("FR-032-AC-49")]
    fn candidates(&self, language: Language, name: &str, files: Option<&[String]>) -> Vec<usize> {
        let mut keys: Vec<&str> = Vec::new();
        let mut found: Vec<usize> = Vec::new();
        match language {
            Language::Rust => keys.extend(name.split("::")),
            Language::Python => {
                let function = python_path(name).1;
                keys.push(function);
                let ends = function.match_indices('_').map(|(at, _)| at);
                keys.extend(ends.filter_map(|at| function.get(..at)));
            }
            Language::Script => {
                let starts = name.char_indices().filter(|(at, first)| {
                    let before = name.get(..*at).unwrap_or("");
                    !(is_letter(*first) && before.ends_with(is_letter))
                });
                keys.extend(starts.filter_map(|(at, _)| name.get(at..)));
                for word in name
                    .split(|c: char| !is_letter(c))
                    .filter(|w| !w.is_empty())
                {
                    let cuts = word.char_indices().map(|(at, _)| at).skip(1);
                    let cuts: Vec<(&str, &str)> = cuts.map(|at| word.split_at(at)).collect();
                    let starts = cuts.iter().map(|(start, _)| Word::Start(start));
                    let ends = cuts.iter().map(|(_, end)| Word::End(end));
                    let whole = [Word::Whole(word), Word::Start(word), Word::End(word)];
                    for key in whole.into_iter().chain(starts).chain(ends) {
                        found.extend(self.worded.get(&key).into_iter().flatten());
                    }
                }
                for file in files.unwrap_or_default() {
                    found.extend(self.wordless.get(file.as_str()).into_iter().flatten());
                }
            }
        }
        for key in keys {
            found.extend(self.named.get(&(language, key)).into_iter().flatten());
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    /// The tests that a result can be a result of, each with its index.
    #[implements("FR-032-AC-45", "FR-032-AC-46")]
    fn fitting(&self, language: Language, name: &str, asked: &Asked<'_>) -> Vec<(usize, &'a Test)> {
        let candidates = self.candidates(language, name, asked.files);
        let tests = candidates
            .into_iter()
            .filter_map(|number| Some((number, self.sources.tests.get(number)?)));
        let mut fitting: Vec<((usize, &Test), bool)> = tests
            .filter(|(_, test)| asked.files.is_none_or(|files| files.contains(&test.path)))
            .filter_map(|(number, test)| {
                let (fits, is_known) = match &test.marker.form {
                    Form::Rust { cases, modules } => {
                        (self.is_rust_name(name, test, *cases, modules), true)
                    }
                    Form::Python { expanded, classes } => {
                        (is_python_name(name, test, *expanded, classes), true)
                    }
                    Form::Script { titles } => {
                        let is_known = titles.last()?.known().is_some();
                        let is_proof = is_known || asked.files.is_some() || asked.is_known_tool;
                        (is_proof && is_made_of(name, titles), is_known)
                    }
                };
                fits.then_some(((number, test), is_known))
            })
            .collect();
        let has_known = fitting.iter().any(|(_, is_known)| *is_known);
        fitting.retain(|(_, is_known)| *is_known || !has_known);
        fitting.into_iter().map(|(test, _)| test).collect()
    }

    /// Whether a Rust name is this test's, with a case after the function.
    fn is_rust_name(&self, name: &str, test: &Test, cases: bool, modules: &[String]) -> bool {
        let segments: Vec<&str> = name.split("::").collect();
        let last = segments.len().saturating_sub(1);
        let mut functions = segments
            .iter()
            .enumerate()
            .filter(|(at, segment)| **segment == test.marker.symbol && (*at == last || cases));
        functions.any(|(at, _)| {
            let named = segments.get(..at).unwrap_or_default();
            self.sources.paths.leads_to(named, &test.path, modules)
        })
    }
}

/// The modules and classes that a Python name gives, and its function. The
/// parameter id is no part of either.
fn python_path(name: &str) -> (Vec<&str>, &str) {
    let head = match name.split_once('[') {
        Some((head, _)) if name.ends_with(']') => head,
        _ => name,
    };
    let mut path: Vec<&str> = head
        .split([':', '.', '/'])
        .filter(|part| !part.is_empty())
        .collect();
    let function = path.pop().unwrap_or(head);
    if head.contains(".py::") {
        path.retain(|part| *part != "py");
    }
    (path, function)
}

fn is_python_name(name: &str, test: &Test, expanded: bool, classes: &[String]) -> bool {
    let (named, function) = python_path(name);
    let numbered = function
        .strip_prefix(test.marker.symbol.as_str())
        .and_then(|rest| rest.strip_prefix('_'))
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    let path = test
        .path
        .trim_end_matches(".py")
        .trim_end_matches("/__init__");
    let own: Vec<&str> = path
        .split('/')
        .chain(classes.iter().map(String::as_str))
        .collect();
    (function == test.marker.symbol || (expanded && numbered)) && own.ends_with(&named)
}

/// What is known of a result before its name is compared.
struct Asked<'q> {
    /// The files it names, when it names one.
    files: Option<&'q [String]>,
    is_known_tool: bool,
}

/// A documentation example: its file and the line that opens it.
fn documentation_example(name: &str) -> Option<(&str, usize)> {
    let (path, item) = name.split_once(" - ")?;
    let (_, line) = item.split_once("(line ")?;
    let (line, mode) = line.split_once(')')?;
    let is_mode = matches!(
        mode,
        "" | " - compile" | " - compile fail" | " - should panic"
    );
    Some((path, line.parse().ok().filter(|_| is_mode)?))
}

/// Decide every test result of a run.
#[implements("FR-032-AC-35", "FR-032-AC-37", "FR-032-AC-41")]
pub(super) fn decide<'a, S: EvidenceSource + ?Sized>(
    source: &S,
    run: &'a RunRecord,
    index: &Index<'_>,
    files: &mut Files<'_, S>,
    unread: &[String],
) -> Result<Vec<Verdict<'a>>, EvidenceError> {
    let known = languages(run);
    let has_exempt = has_exempt_results(run);
    let mut verdicts = Vec::new();
    // Results that a file in an unread language may hold.
    let mut in_doubt: Vec<(usize, BTreeSet<String>)> = Vec::new();
    let mut led_to: Vec<Option<usize>> = Vec::new();
    let mut read: Vec<Vec<String>> = Vec::new();
    let mut wanted = Names::default();
    let mut examples = Examples::new(source);
    for entry in test_entries(run) {
        let name = own_name(run, entry.symbol.as_str());
        let mut decision = decide_one(entry, name, known, index, files, &mut examples)?;
        led_to.push(decision.only_test);
        read.push(decision.files);
        if has_exempt && leads_to_no_test(&decision.state) {
            decision.state = State::Exempt;
            decision.by_name_alone = known.is_none();
        }
        if decision.by_name_alone {
            let names = names_of(name);
            for name in &names {
                wanted.add(name.clone());
            }
            in_doubt.push((verdicts.len(), names));
        }
        let state = decision.state;
        verdicts.push(Verdict { entry, state });
    }
    let held = wanted.find_in(source, unread)?;
    for (number, names) in in_doubt {
        let holder = names.iter().find_map(|name| held.get(name));
        if let (Some(path), Some(verdict)) = (holder, verdicts.get_mut(number)) {
            let reason = UninspectedReason::LanguageNotRead;
            verdict.state = State::NotInspected(reason, Some(path.clone()));
            // The test that ran can be the one in that file.
            if let Some(test) = led_to.get_mut(number) {
                *test = None;
            }
        }
    }
    // Only now is it known which test functions ran, whatever the outcome.
    let ran: HashSet<usize> = led_to.into_iter().flatten().collect();
    let unplaced = index.sources.unplaced(&ran);
    for (verdict, files) in verdicts.iter_mut().zip(&read) {
        place(&mut verdict.state, files, &unplaced);
    }
    verdicts.retain(|verdict| !matches!(verdict.state, State::Exempt));
    Ok(verdicts)
}

/// Withdraw "inspected" when one of the `files` of the result's tests has a
/// stand-in that is in no test known to have run: the test can depend on it.
#[implements("FR-032-AC-50")]
fn place(state: &mut State, files: &[String], unplaced: &BTreeMap<&str, u64>) {
    let mut lines = files
        .iter()
        .filter_map(|path| Some((path, unplaced.get(path.as_str())?)));
    if let State::Inspected(stand_ins) = state
        && let Some((path, line)) = lines.next()
    {
        *state = State::Unplaced(path.clone(), *line, std::mem::take(stand_ins));
    }
}

/// Whether nothing that was read is a test of the result.
const fn leads_to_no_test(state: &State) -> bool {
    use UninspectedReason::{FileNotRead, LanguageNotRead, NoTestFound, PathOutsideRepository};
    matches!(
        state,
        State::NotInspected(
            FileNotRead | LanguageNotRead | NoTestFound | PathOutsideRepository,
            _
        )
    )
}

struct Decision {
    state: State,
    /// The index of the test function that the result leads to, when it is the
    /// only one: a tie does not say which one ran.
    only_test: Option<usize>,
    /// The files of the test functions or of the documentation example.
    files: Vec<String>,
    /// Neither the tool nor a file said that the test is in a language that is
    /// read.
    by_name_alone: bool,
}

fn decide_one<S: EvidenceSource + ?Sized>(
    entry: &RunEntry,
    symbol: &str,
    known: Option<&'static [Language]>,
    index: &Index<'_>,
    files: &mut Files<'_, S>,
    examples: &mut Examples<'_, S>,
) -> Result<Decision, EvidenceError> {
    use UninspectedReason::{LanguageNotRead, NoTestFound};
    const ALL: &[Language] = &[Language::Rust, Language::Python, Language::Script];
    let decided = |state| Decision {
        state,
        only_test: None,
        files: Vec::new(),
        by_name_alone: false,
    };
    let judged = |found: Vec<Found>| Decision {
        files: found.iter().map(|test| test.path.clone()).collect(),
        ..decided(judge(found))
    };
    let refused = |reason, path| State::NotInspected(reason, path);
    let languages = known.unwrap_or(ALL);
    if languages.is_empty() {
        return Ok(Decision {
            by_name_alone: true,
            ..decided(refused(LanguageNotRead, None))
        });
    }
    let example = documentation_example(symbol).filter(|_| languages.contains(&Language::Rust));
    let named = entry.path.as_deref().or(example.map(|(path, _)| path));
    let mut named = named.map(|path| files.named(path));
    if let Some((_, line)) = example {
        return Ok(match named {
            Some(Named::Read(paths)) => judged(examples.read(&paths, line)?),
            Some(Named::NotRead(reason, path)) => decided(refused(reason, path)),
            None => decided(refused(NoTestFound, None)),
        });
    }

    let titled = comparable(symbol);
    let mut title = titled.as_str();
    // The file in front of a title is as good as a stated path.
    let mut missing = None;
    let has_script = languages.contains(&Language::Script);
    let split = Files::<S>::split_script_name(&titled).filter(|_| has_script);
    if let Some((file, rest)) = split {
        match (files.named(file), &named) {
            (found @ Named::Read(_), None) => {
                named = Some(found);
                title = rest;
            }
            (Named::Read(_), Some(_)) => title = rest,
            (Named::NotRead(reason, path), _) => missing = Some((reason, path)),
        }
    }
    let asked = Asked {
        files: match &named {
            Some(Named::Read(paths)) => Some(paths),
            Some(Named::NotRead(reason, path)) => {
                return Ok(decided(refused(*reason, path.clone())));
            }
            None => None,
        },
        is_known_tool: known.is_some(),
    };
    let fitting = languages.iter().flat_map(|language| {
        let name = if *language == Language::Script {
            title
        } else {
            symbol
        };
        index.fitting(*language, name, &asked)
    });
    let fitting: Vec<(usize, &Test)> = fitting.collect();
    let is_named = asked.files.is_some();
    if fitting.is_empty() {
        let (reason, path) = missing.unwrap_or((NoTestFound, None));
        return Ok(Decision {
            by_name_alone: known.is_none() && !is_named,
            ..decided(refused(reason, path))
        });
    }
    let only_test = match fitting.as_slice() {
        [(number, _)] => Some(*number),
        _ => None,
    };
    let found = fitting.into_iter().map(|(_, test)| Found {
        path: test.path.clone(),
        stand_ins: test.marker.end.map(|_| test.stand_ins.clone()),
    });
    Ok(Decision {
        only_test,
        by_name_alone: known.is_none() && !is_named,
        ..judged(found.collect())
    })
}

/// One test that fits a result; no stand-ins when its end is not known.
pub(super) struct Found {
    pub(super) path: String,
    pub(super) stand_ins: Option<Vec<StandIn>>,
}

/// What the tests that fit a result say of it together.
#[implements("FR-032-AC-46", "FR-032-AC-47")]
fn judge(found: Vec<Found>) -> State {
    if found.is_empty() {
        return State::NotInspected(UninspectedReason::NoTestFound, None);
    }
    if let Some(open) = found.iter().find(|test| test.stand_ins.is_none()) {
        let path = Some(open.path.clone());
        return State::NotInspected(UninspectedReason::EndNotFound, path);
    }
    let is_one = found.len() == 1;
    let stand_ins = found.into_iter().flat_map(|test| {
        let held = test.stand_ins.unwrap_or_default().into_iter();
        held.map(move |stand_in| (test.path.clone(), stand_in))
    });
    let stand_ins: Vec<(String, StandIn)> = stand_ins.collect();
    if !is_one && !stand_ins.is_empty() {
        return State::NotInspected(UninspectedReason::SeveralTests, None);
    }
    State::Inspected(stand_ins)
}

/// The names an unread language could give the test of a result.
fn names_of(symbol: &str) -> BTreeSet<String> {
    let symbol = symbol.split_whitespace().collect::<Vec<_>>().join(" ");
    let leaf = symbol.rsplit("::").next().unwrap_or_default();
    let mut names = BTreeSet::from([leaf.to_owned()]);
    // `Press.Stops/0` is the GoogleTest name of `Stops`; a title is no such path.
    let is_path = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '/' | '[' | ']' | '-');
    if leaf.chars().all(is_path) {
        let head = leaf.split('[').next().unwrap_or(leaf);
        let test = head.rsplit('.').next().unwrap_or(head);
        names.insert(test.split('/').next().unwrap_or(test).to_owned());
    }
    names.retain(|name| name.contains(char::is_alphanumeric));
    names
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{Index, Language, Sources, Test};
    use crate::mock_inspection::lexer::Lexed;
    use crate::mock_inspection::markers::test_markers;

    /// Compare `count` results with as many tests of one file.
    fn comparisons(
        language: Language,
        count: usize,
        source: impl Fn(usize) -> String,
        name: impl Fn(usize) -> String,
    ) -> usize {
        let text: String = (0..count).map(source).collect();
        let lexed = Lexed::new(&text, "a.test.ts", language);
        let markers = test_markers(&lexed, language, &BTreeSet::new());
        assert_eq!(markers.len(), count);
        let tests = markers.into_iter().map(|marker| Test {
            path: "a".to_owned(),
            marker,
            stand_ins: Vec::new(),
        });
        let sources = Sources {
            tests: tests.collect(),
            ..Sources::default()
        };
        let index = Index::new(&sources);
        let files = ["a".to_owned()];
        let compared = (0..count).map(|n| index.candidates(language, &name(n), Some(&files)).len());
        compared.sum()
    }

    /// A result is compared with its own test and no other, however many tests
    /// there are.
    #[ix_trace_rs::trace("FR-032-AC-49")]
    #[test]
    fn the_comparisons_grow_with_the_results_and_not_with_the_product() {
        for count in [100, 200] {
            let rust = |n| format!("#[test]\nfn stops_{n}() {{}}\n");
            let compared = comparisons(Language::Rust, count, rust, |n| format!("a::stops_{n}"));
            assert_eq!(compared, count, "Rust");
            let python = |n| format!("def test_stops_{n}():\n    pass\n");
            let name = |n| format!("TestPress.test_stops_{n}[1]");
            assert_eq!(
                comparisons(Language::Python, count, python, name),
                count,
                "Python"
            );
            let title = |n| format!("it('stops at {n}', () => {{}});\n");
            let name = |n| format!("press > stops at {n}");
            assert_eq!(
                comparisons(Language::Script, count, title, name),
                count,
                "titles"
            );
            let template = |n| format!("it(`stops ${{kind}} at {n}`, () => {{}});\n");
            let name = |n| format!("press > stops guard at {n}");
            assert_eq!(
                comparisons(Language::Script, count, template, name),
                count,
                "templates"
            );
            let joined = |n| format!("it.each(rows)('case{n}x%s stops', () => {{}});\n");
            let name = |n| format!("press > case{n}x1 stops");
            assert_eq!(
                comparisons(Language::Script, count, joined, name),
                count,
                "joined"
            );
        }
    }
}
