// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The names of the people in the wind reference, and the pages that show them (FR-266).

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "fixture and result assertions"
)]

use std::{
    collections::BTreeSet,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

use ix_trace_rs::trace;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../tests/fixtures/wind-reference"
);
const WALKTHROUGH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../docs/examples/wind-farm-maintenance-window"
);
/// The digest of the published revision 1.
const V1_DIGEST: &str = "f4be2e5375999d97cf9fdf17e6b1f570157a9f2f3e7bc7d10862b13a29016661";

#[derive(Deserialize)]
struct Names {
    v1: Revision,
    people: Vec<Person>,
}

#[derive(Deserialize)]
struct Revision {
    sha256: String,
}

#[derive(Deserialize)]
struct Person {
    code: String,
    name: String,
    job: String,
    company: String,
}

fn names() -> Names {
    let text = fs::read_to_string(Path::new(FIXTURE).join("names.json")).expect("names file");
    serde_json::from_str(&text).expect("names JSON")
}

/// Every file below `directory`, without the directories named in `skipped`.
fn files(directory: &Path, skipped: &[&str], found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).expect("directory") {
        let entry = entry.expect("directory entry");
        if skipped.iter().any(|name| entry.file_name() == *name) {
            continue;
        }
        if entry.file_type().expect("file type").is_dir() {
            files(&entry.path(), skipped, found);
        } else {
            found.push(entry.path());
        }
    }
}

/// Whether a word of a page is a person code. `EV-T7-SUP-ATTEMPT` is one word and no code.
fn is_code(word: &str, people: &[Person]) -> bool {
    people.iter().any(|person| person.code == word)
        || ((word.starts_with("OP-") || word.starts_with("SUP-"))
            && word.bytes().all(|b| b.is_ascii_uppercase() || b == b'-'))
}

/// The codes of a text, each with the byte offset where it starts.
fn codes<'a>(text: &'a str, people: &[Person]) -> Vec<(usize, &'a str)> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .filter(|word| is_code(word, people))
        .map(|word| (word.as_ptr() as usize - text.as_ptr() as usize, word))
        .collect()
}

/// A page without its Markdown and HTML markup, with each run of spaces as one space.
fn plain(line: &str) -> String {
    let mut text = String::new();
    let mut tag = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '<' if chars
                .peek()
                .is_some_and(|next| next.is_ascii_alphabetic() || *next == '/') =>
            {
                tag = true;
            }
            '>' if tag => tag = false,
            '`' | '*' => {}
            _ if tag => {}
            c if c.is_whitespace() => {
                if !text.ends_with(' ') {
                    text.push(' ');
                }
            }
            c => text.push(c),
        }
    }
    text.trim().to_owned()
}

/// The capitalized words that a text ends with, when there are two or more.
fn ending_name(text: &str) -> Option<String> {
    let mut words: Vec<&str> = text
        .rsplit(' ')
        .take_while(|word| is_name_word(word))
        .collect();
    words.reverse();
    (words.len() > 1).then(|| words.join(" "))
}

fn is_name_word(word: &str) -> bool {
    let mut chars = word.chars();
    chars.next().is_some_and(char::is_uppercase)
        && chars.clone().next().is_some()
        && chars.all(char::is_lowercase)
}

/// The forms of a job that a page can show, in lower case: the part before a comma, and all of it.
fn job_forms(job: &str) -> [String; 2] {
    let job = job.to_lowercase();
    let title = job.split_once(',').map_or(job.as_str(), |(title, _)| title);
    [title.to_owned(), job]
}

/// What is wrong with the people of one page.
fn page_problems(page: &str, people: &[Person]) -> BTreeSet<String> {
    let mut problems = BTreeSet::new();
    let shown_text = page.lines().map(plain).collect::<Vec<_>>().join(" ");
    for (at, code) in codes(&shown_text, people) {
        let Some(person) = people.iter().find(|person| person.code == code) else {
            problems.insert(format!("{code}: no name"));
            continue;
        };
        if !shown_text.contains(&person.name) {
            problems.insert(format!("{code}: no name"));
        }
        let (before, after) = (&shown_text[..at], &shown_text[at + code.len()..]);
        if let Some(before) = before
            .strip_suffix(" (")
            .or_else(|| before.strip_suffix(", "))
        {
            if let Some(name) = ending_name(before).filter(|name| !name.ends_with(&person.name)) {
                problems.insert(format!("{code}: shown as {name}"));
            }
            for other in people.iter().filter(|other| other.code != code) {
                let lower = before.to_lowercase();
                if before.ends_with(&other.name)
                    || job_forms(&other.job).iter().any(|job| lower.ends_with(job))
                {
                    problems.insert(format!("{code}: shown as {}", other.name));
                }
            }
        }
        if let Some(after) = after
            .strip_prefix(" (")
            .or_else(|| after.strip_prefix(", "))
        {
            for other in people.iter().filter(|other| other.code != code) {
                if after.starts_with(&other.name) {
                    problems.insert(format!("{code}: shown as {}", other.name));
                }
            }
        }
    }
    for line in page
        .lines()
        .filter(|line| line.trim_start().starts_with('|'))
    {
        row_problems(line, people, &mut problems);
    }
    problems
}

/// A table row that has one code must not name another person or job in another cell.
fn row_problems(line: &str, people: &[Person], problems: &mut BTreeSet<String>) {
    let cells: Vec<String> = line.split('|').map(plain).collect();
    let mut coded = cells
        .iter()
        .filter_map(|cell| people.iter().find(|person| person.code == *cell));
    let (Some(person), None) = (coded.next(), coded.next()) else {
        return;
    };
    for cell in &cells {
        let lower = cell.to_lowercase();
        let job = lower.strip_prefix("the ").unwrap_or(&lower);
        let other = people.iter().any(|other| {
            other.code != person.code
                && (other.name == *cell || job_forms(&other.job).iter().any(|form| form == job))
        });
        let unknown = ending_name(cell).is_some_and(|name| name == *cell)
            && *cell != person.name
            && !people.iter().any(|known| known.company == *cell);
        if other || unknown {
            problems.insert(format!("{}: shown as {cell}", person.code));
        }
    }
}

#[test]
#[trace("FR-266-AC-7")]
fn each_actor_of_revision_1_has_one_name_job_and_company() {
    let v1 = Path::new(FIXTURE).join("v1");
    let records: Value =
        serde_json::from_str(&fs::read_to_string(v1.join("records.json")).expect("records"))
            .expect("records JSON");
    let rows = records.as_array().expect("rows");
    let kind = |kind: &'static str| rows.iter().filter(move |row| row["kind"] == kind);
    let actors: BTreeSet<&str> = kind("actor")
        .map(|row| row["actor_id"].as_str().expect("actor"))
        .collect();
    let people = names().people;

    let codes: BTreeSet<&str> = people.iter().map(|person| person.code.as_str()).collect();
    let distinct: BTreeSet<&str> = people.iter().map(|person| person.name.as_str()).collect();
    assert_eq!(codes, actors);
    assert_eq!(people.len(), codes.len(), "one entry for each code");
    assert_eq!(people.len(), distinct.len(), "no name for two codes");
    for person in &people {
        assert!(!person.name.trim().is_empty() && !person.job.trim().is_empty());
        let actor = kind("actor")
            .find(|row| row["actor_id"] == person.code.as_str())
            .expect("actor record");
        let company = kind("organisation")
            .find(|row| row["organisation_id"] == actor["organisation_id"])
            .expect("organisation record");
        assert_eq!(company["label"], person.company.as_str(), "{}", person.code);
    }
}

#[test]
#[trace("FR-266-AC-7")]
fn revision_1_is_byte_for_byte_the_published_one() {
    let v1 = Path::new(FIXTURE).join("v1");
    let mut found = Vec::new();
    files(&v1, &[], &mut found);
    found.sort();
    let mut lines = String::new();
    for file in found {
        let path = file.strip_prefix(&v1).expect("path in v1");
        let digest = Sha256::digest(fs::read(&file).expect("fixture file"));
        writeln!(lines, "{digest:x}  {}", path.display()).expect("digest line");
    }
    assert_eq!(format!("{:x}", Sha256::digest(lines)), V1_DIGEST);
    assert_eq!(names().v1.sha256, V1_DIGEST);
}

#[test]
#[trace("FR-266-AC-8")]
fn the_walkthrough_pages_name_each_code_they_show() {
    let people = names().people;
    let mut pages = Vec::new();
    // `inputs` holds records, not pages, and `.module-home` the installed modules.
    files(
        Path::new(WALKTHROUGH),
        &["inputs", ".module-home"],
        &mut pages,
    );
    pages.retain(|path| path.extension().is_some_and(|extension| extension == "md"));
    let mut with_codes = 0;
    for page in pages {
        let text = fs::read_to_string(&page).expect("page");
        with_codes += usize::from(!codes(&text, &people).is_empty());
        assert_eq!(
            page_problems(&text, &people),
            BTreeSet::new(),
            "{}",
            page.display()
        );
    }
    assert!(with_codes >= 2, "the walkthrough and its replay show codes");
}

#[test]
#[trace("FR-266-AC-8")]
fn a_page_with_a_wrong_or_missing_name_is_reported() {
    let people = names().people;
    let cases = [
        ("`VENDOR` reads T7.", "VENDOR: no name"),
        ("`OP-NIGHT` reads T7.", "OP-NIGHT: no name"),
        (
            "Ilan Roque reads. Kim Aster (`VENDOR`) reads.",
            "VENDOR: shown as Kim Aster",
        ),
        (
            "Ilan Roque reads. <b>Noor Halvard</b>, `VENDOR`",
            "VENDOR: shown as Noor Halvard",
        ),
        (
            "Ilan Roque reads. **Kim\nAster** (`VENDOR`)",
            "VENDOR: shown as Kim Aster",
        ),
        (
            "`VENDOR` (Noor Halvard) and Ilan Roque",
            "VENDOR: shown as Noor Halvard",
        ),
        (
            "Ilan Roque\n\n| `VENDOR` | Kim Aster |",
            "VENDOR: shown as Kim Aster",
        ),
        (
            "Ilan Roque\n\n| Access administrator | `VENDOR` |",
            "VENDOR: shown as Access administrator",
        ),
        (
            "Ilan Roque reads. The access administrator (`VENDOR`)",
            "VENDOR: shown as Jorun Askeland",
        ),
        (
            "Ilan Roque reads. North site manager (`VENDOR`)",
            "VENDOR: shown as Noor Halvard",
        ),
        (
            "Ilan Roque\n\n| The access administrator | `VENDOR` |",
            "VENDOR: shown as The access administrator",
        ),
        (
            "Ilan Roque\n\n| North site manager | `VENDOR` |",
            "VENDOR: shown as North site manager",
        ),
    ];
    for (page, problem) in cases {
        let found = page_problems(page, &people);
        assert!(found.contains(problem), "{page}: {found:?}");
    }
    let whole = "**Ilan Roque** (`VENDOR` in the records) sent `EV-T7-SUP-ATTEMPT`.\n\n\
                 | `VENDOR` | Ilan Roque | Visiting engineer | Mere Turbine Works |";
    assert_eq!(page_problems(whole, &people), BTreeSet::new());
}
