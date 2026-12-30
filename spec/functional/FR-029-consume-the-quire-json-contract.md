---
id: FR-029
title: "Consume the published quire JSON contract"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/FR-058"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quire-rs/FR-055"
    type: "traces_to"
  - target: "ix://agent-ix/quire-rs/FR-053"
    type: "traces_to"
---

# FR-029: Consume the published quire JSON contract

## Description

`quoin` SHALL validate every quire payload it reads against the schema and
types of the `quire-rs` engine it links (`quoin-quire`, at the version
`Cargo.lock` records), and SHALL return a result naming every failing path
rather than panicking.

Quoin links `quire-rs` in process. It spawns no `quire` subprocess, reads no
`quire --version`, records no minimum version and compares none: the locked
crate is the whole provenance, and Cargo already refuses a mismatched build.
For the `assurance-v1` export it validates against the schema the crate
exposes (`quire_rs::assurance::ASSURANCE_V1_SCHEMA`); coverage, properties and
other payloads are read into the engine's own types. Quoin keeps no copy of a
schema, reads none from the network, and hashes none.

## Inputs

- A coverage, properties or assurance payload produced by the linked engine,
  or supplied as JSON text.

## Outputs

- A validated, typed payload, or a violation naming every failing path.

## Behavior

- The parse functions in `quoin-quire` SHALL parse and validate in one call, so
  no caller holds an unvalidated payload, and SHALL return a violation on a JSON
  parse failure rather than panicking.
- When the linked engine reports that traceability declarations of the selected
  modules failed to load, whether through a coverage error or through a
  relation-report error, `quoin-quire` SHALL return the typed error
  `Error::TraceabilityDeclarationsDropped` with the stable code `QQ-1022`.
- `Error::TraceabilityDeclarationsDropped` SHALL carry every dropped declaration
  as a typed `(module, kind, item)` record in the engine's order, with `kind`
  as the engine's kind token.
- `Error::TraceabilityDeclarationsDropped` SHALL render each dropped declaration
  on its own line of its message.
- When a whole `traceability:` section cannot be read, `quoin-quire` SHALL
  report it as the record with kind `traceability_section` and item
  `traceability`, exactly as the engine records it.
- `QQ-1022` SHALL map to the exit-taxonomy class `Refused`, the class of
  `QQ-1020` (`TraceabilityModelUndeclared`).
- The envelope for `QQ-1022` SHALL carry the context key `quire_code` with the
  value `QQ-1022`.
- The envelope for `QQ-1022` SHALL carry the context key `dropped_declarations`,
  whose value is one line per dropped declaration in the engine's order, each
  line written `module=<module> kind=<kind> item=<item>`.
- `quoin-quire` SHALL map the engine's coverage errors with an exhaustive
  match, so that a new engine variant fails the build.
- `quoin-quire` SHALL map both engine drop errors, the coverage error and the
  relation-report error, to `QQ-1022`, and SHALL NOT map either to the
  design-join code `QQ-1110`.
- If any declaration was dropped, then every operation or command that computes
  over the merged traceability model SHALL refuse with `QQ-1022` before
  computing and SHALL emit no report, matrix, export, record or dossier.
- If any declaration was dropped, then a command SHALL report `QQ-1022`, not the
  absent-model code `QQ-1020`, including when every declaration was dropped and
  the merged model is empty.
- A command that refuses with `QQ-1022` SHALL exit with the `Refused` exit
  status, SHALL write the code `QQ-1022` and each dropped declaration to stderr,
  and SHALL write nothing to stdout.
- Each code path that reads the merged model itself (the trace-tag walk behind
  `quoin-suite-trace`, `quoin formal-rules status`, the formal-rules declaration
  read used by `dossier assurance`, and the `quoin-quire` evidence compute, which
  re-reads the model after the shared walk) SHALL ask the engine whether
  declarations were dropped before it reads the model, and SHALL do so before
  any absent-model check.
- If any declaration was dropped, then `quoin_quire::assurance::build` SHALL
  refuse with `QQ-1022`.
- The commands governed by the refusal are those that reach the merged model
  through `quire.coverage`, `quire.design_matrix`, `quire.design_join`, the
  flow-report compute, the evidence compute, the assurance export or the
  trace-tag walk. At the time of writing they are `quoin matrix`, `quoin advise`,
  `quoin evidence record`, `quoin evidence audit`, `quoin formal-rules coverage`,
  `quoin formal-rules status`, and `quoin-suite-trace`. Dossier operations that
  consume the same typed model also receive the refusal. `quoin completeness`
  and `quoin validate` do not read the model.

- The linked engine **SHALL** read C, C++, C#, Ada and SPARK sources beside its
  other languages, so a tree that holds them, or a module that declares a tag
  form for them, is computed, not refused.
- The linked engine **SHALL** read Java sources in the same way, so a tree that
  holds `.java` files, or a module that declares a Java tag form, is computed,
  not refused.
- The linked engine **SHALL** read Go sources in the same way, including the Go
  call and directive tag forms of a module (quire-rs FR-051).
- When the source walk of the engine warns about a file or a declaration,
  `quoin matrix`, `quoin advise`, `quoin evidence record`,
  `quoin evidence audit` and `quoin formal-rules coverage` **SHALL** write the
  warning to stderr with the code `source-warning`, the text of the engine and
  the path of the file, and the warning **SHALL NOT** change the output on
  stdout or the exit status.
- When the walk gives more than ten warnings of one kind, those commands
  **SHALL** write the first ten and then one line with the number of warnings of
  that kind that are left.
- When the walk cannot read a source file, those commands **SHALL** name the file
  on stderr with the code `source-unreadable`. The file **SHALL NOT** change the
  output on stdout or the exit status, except where FR-030-AC-49 leaves a test not
  evaluated: the file holds the id of its criterion or of a test case in the
  criterion's row, or the stored test was last found in the file. A file with a NUL
  byte (UTF-16, for example) counts as holding every id. `quoin evidence audit
  --strict` is the one exception on the exit status, and `quoin evidence audit`
  the one on stdout (both below).
- When the engine reports a document that it did not read, those commands
  **SHALL** name the first ten on stderr with their reasons, under the code
  `document-unreadable`, and the number left.
- When a document or a source file was not read, `quoin evidence audit --strict`
  **SHALL** exit as for a finding.
- When a document or a source file was not read, `quoin evidence audit`
  **SHALL** name it in its report on stdout, under `unreadInputs` with `--json`,
  and **SHALL NOT** report that there is nothing to report.
- When the engine reports that a document number, a row id or a frontmatter key
  is given twice, or that a row was not read, those commands **SHALL** name the
  first ten on stderr with the code `requirement-ambiguous`, the reason token of
  the engine, its text and the path, and the number left. These are the reasons
  for which `quire matrix --strict` refuses (quire-rs FR-050-AC-84, AC-91).
- When a requirement is ambiguous in this way, `quoin evidence audit` **SHALL**
  name it in its report on stdout, under `ambiguousRequirements` with `--json`,
  and **SHALL NOT** report that there is nothing to report, and
  `quoin evidence audit --strict` **SHALL** exit as for a finding.
- When a test names an id that the documents give to no criterion or test case,
  so that it backs nothing, those commands **SHALL** name the first ten such tests on stderr with the code `trace-id-unknown`, and the
  number left. This **SHALL NOT** change the output on stdout or the exit status.

### Links of a record

The last part of a link target does not identify a record: ids such as `StR-001` repeat in every repository. The record
reader of `quoin-quire` therefore gives the target of each relationship exactly as written, beside its last part. A
caller that decides whether a link names a record of its own repository SHALL compare owner, repository and id, with the
owner and the repository compared without regard to ASCII case (quire-rs [FR-038](ix://agent-ix/quire-rs/FR-038),
AC-10).

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-029-CON-1 | quoin SHALL NOT restate the published schemas as hand-written validators. The duplication is the failure being closed; using the linked engine's schema and types is the whole mechanism. | Architecture | Inspection |
| FR-029-CON-2 | quoin SHALL NOT fetch a schema at runtime. Every command path stays network-free. | Architecture | Inspection |
| FR-029-CON-3 | The schemas quoin validates against SHALL mirror the publisher's open/closed decision for every vocabulary rather than second-guessing it. Closing `diagnostics[].reason` would reject a newer engine's payload that a consumer could otherwise read. | Architecture | Test |

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-029-AC-1 | Withdrawn: required each schema copy to hash to a recorded value. quoin keeps no copy, so nothing remains to check (id not reused). | Withdrawn |
| FR-029-AC-2 | A conformant coverage payload and a conformant properties payload each validate. | Test |
| FR-029-AC-3 | A payload missing a required key or using a value outside a closed engine enum is rejected, and the report names the failing path. Additive fields in open engine objects remain readable. | Test |
| FR-029-AC-4 | Unreadable JSON is reported as a named violation rather than a panic. | Test |
| FR-029-AC-5 | Withdrawn: a minimum-version premise on a `quire` subprocess. Quoin links the engine in process; there is no version to read or compare (id not reused). | Withdrawn |
| FR-029-AC-6 | Withdrawn with AC-5: no version comparison remains (id not reused). | Withdrawn |
| FR-029-AC-7 | Withdrawn: described the former TypeScript validators' optional-key fixtures (id not reused). | Withdrawn |
| FR-029-AC-8 | Withdrawn earlier; id not reused. | Withdrawn |
| FR-029-AC-9 | Withdrawn: described payloads emitted by a selected `QUIRE` binary against TypeScript validators; the engine is linked in process (id not reused). | Withdrawn |
| FR-029-AC-10 | Withdrawn: surfaced a subprocess's stderr; no subprocess exists (id not reused). | Withdrawn |
| FR-029-AC-11 | Withdrawn: a subprocess `maxBuffer`; no subprocess exists (id not reused). | Withdrawn |
| FR-029-AC-12 | Withdrawn: subprocess death causes; no subprocess exists (id not reused). | Withdrawn |
| FR-029-AC-13 | Withdrawn: TypeScript interfaces against the coverage schema; the types are the engine's own Rust types (id not reused). | Withdrawn |
| FR-029-AC-15 | A coverage run over modules where one declaration fails to load returns `TraceabilityDeclarationsDropped` with code `QQ-1022`, not `QQ-1020`, carrying one `(module, kind, item)` record per dropped declaration. | Test |
| FR-029-AC-16 | The message of the error renders every dropped declaration on its own line with its module, kind and item. | Test |
| FR-029-AC-17 | A module whose whole `traceability:` section cannot be read yields the record with kind `traceability_section` and item `traceability`. | Test |
| FR-029-AC-18 | `QQ-1022` maps to `Refused`, and its envelope carries `quire_code` `QQ-1022` and a `dropped_declarations` value with one `module=<module> kind=<kind> item=<item>` line per dropped declaration in engine order. | Test |
| FR-029-AC-19 | A dropped declaration reported by the engine's relation-report error maps to `QQ-1022` through `quire.design_join` and the flow-report compute, and never to `QQ-1110`. | Test |
| FR-029-AC-20 | A scope where every declaration is dropped, so the merged model is empty, is refused with `QQ-1022` by each of the coverage, evidence, flow-report and assurance-export computes and by `quoin formal-rules status`, never with `QQ-1020`. | Test |
| FR-029-AC-21 | For each command named in the Behavior list, a scope with a dropped declaration exits with the `Refused` status, writes `QQ-1022` and each dropped declaration to stderr, writes nothing to stdout and writes no output document. | Test |
| FR-029-AC-22 | The trace-tag walk behind `quoin-suite-trace`, `quoin formal-rules status`, the formal-rules declaration reader, the evidence compute, and `quoin_quire::assurance::build` each refuse with `QQ-1022` on a scope with a dropped declaration. | Test |
| FR-029-AC-23 | For each command named in the Behavior list, the same scope without a dropped declaration exits 0 and produces that command's normal output: its report, matrix, export, record or dossier. | Test |
| FR-029-AC-24 | A tagged C test and a tagged C++ test, under a module that declares a C and a C++ comment tag form, each count as tagged in `quoin matrix`; the same tree under a module without those forms exits 0. | Test |
| FR-029-AC-25 | For each command named for source warnings, a tree with a source declaration the engine warns about writes `source-warning` with that file to stderr, names a source file the engine cannot read under `source-unreadable`, and writes the same stdout and exit status as the tree without them when the unread file is plain text, holds no id of a criterion or of a test case in its row, does not contain the name of a test whose result names no file, and no stored test was last found in it. When it contains such a name, that result is ambiguous (FR-030-AC-62). When it holds the id of a criterion, `quoin matrix` and `quoin evidence audit` show a recorded test of that criterion that the source does not name as not evaluated (FR-030-AC-49), and the tests of every other criterion as without the file. | Test |
| FR-029-AC-26 | A tree with more than ten source warnings of one kind writes ten of them and then one line with the number left, for each such kind on its own. | Test |
| FR-029-AC-27 | For a relationship target that is a bare id, a full address of this repository, one of another repository with the same id, and one with another letter case in the owner, the record reader gives each target exactly as written beside its short id and its type. Each spelling is a link of its own. | Test |
| FR-029-AC-28 | For a section with two tables and a sentence between them, a table under a level-3 heading of the section, a second section with the same heading, a table under the document title and one before the first heading, the record reader gives each table in document order with the headings above it. The member with the first table of each level-2 section is the same as before. A section with one table gives this one table in both. A table in a fenced code block is not given. | Test |
| FR-029-AC-29 | A document whose parts stand in two tables of one section, under a sub-heading and in a second section with the same heading gives every part, in document order. | Test |
| FR-029-AC-30 | For a document with text before the first heading, under the title, in a level-2 section, under a level-3 heading of it and in a second section with the same heading, the record reader gives each text in document order with the headings above it. The member with one text for each level-2 section is the same as before. | Test |
| FR-029-AC-31 | Under a module that declares an Ada comment tag form, a tagged test procedure in an `.adb` file counts as tagged in `quoin matrix`, and an untagged one does not. A `.adb` file that the engine cannot read whole tags nothing and is named on stderr under `source-unreadable`. | Test |
| FR-029-AC-32 | A C++ header that names a criterion and holds `class LAMP_API Lamp : public Device`, or a class with `Q_OBJECT`, is read: `quoin matrix` and `quoin evidence audit` evaluate a recorded test of that criterion that the source does not name, and no `source-unreadable` or `source-warning` diagnostic names the header. | Test |
| FR-029-AC-33 | The assurance export of the library refuses a tree that holds a minified JavaScript file and names the file, while the coverage computation over the same tree answers. | Test |
| FR-029-AC-34 | Under a module that declares Java annotation forms (`syntax: java_annotation`), the module loads, `quoin matrix` counts a test method that carries a test mark as tagged and names the file of a marked type and method as the code of the criterion. The same id in a comment counts as neither. A `.java` file that the engine cannot read whole tags nothing and is named on stderr under `source-unreadable`. | Test |
| FR-029-AC-35 | Under a module that declares the Go tag forms, a `Test` function in a `_test.go` file that calls `ixtrace.Verifies` with a criterion id counts as tagged in `quoin matrix`, and an untagged one does not. | Test |
| FR-029-AC-36 | For each command named for source warnings, a tree with a spec document that the engine cannot read (not UTF-8, a frontmatter block that is not closed, a symbolic link) names that file and the reason on stderr under `document-unreadable`; the same tree without it writes no such line. | Test |
| FR-029-AC-37 | `quoin evidence audit --strict` over a tree whose audit is otherwise clean exits 0, and exits nonzero once a spec document or a source file is not read, naming it; without `--strict` the exit status is unchanged. The report on stdout names it, under `unreadInputs` with `--json`, and does not say `nothing to report`. | Test |
| FR-029-AC-38 | Over a tree in which one criterion id is on two rows with opposite texts, or one document number is in two documents, `quoin matrix`, `quoin advise` and `quoin evidence audit` name the id and the file on stderr under `requirement-ambiguous`; the tree without it writes no such line. | Test |
| FR-029-AC-39 | `quoin evidence audit --strict` over a tree whose audit is otherwise clean exits nonzero once a requirement is ambiguous, and the report names it, under `ambiguousRequirements` with `--json`, and does not say `nothing to report`; without `--strict` the exit status is unchanged. | Test |
| FR-029-AC-40 | For a tree with 12 tests that name ids of no criterion or test case, `quoin matrix`, `quoin advise` and `quoin evidence audit` name ten of them with id, test and file under `trace-id-unknown`, then the number left, and the exit status, also with `--strict`, is unchanged. | Test |

## Dependencies

- **Upstream**: quire-rs [FR-055](ix://agent-ix/quire-rs/FR-055) (the published schemas), quire-rs [FR-058](ix://agent-ix/quire-rs/FR-058) (the dropped-declaration refusal, AC-47), [FR-053](ix://agent-ix/quire-rs/FR-053) (the obligation records the payloads carry)
- **Downstream**: the `quoin evidence` verbs, which are the first production consumer of these models

> **CR note (PLAT-3545, PLAT-3529, 2026-12-30):** FR-029-AC-38, AC-39 and AC-40 are new. The engine reported these
> cases in its coverage diagnostics, and Quoin passed only the documents that were not read. A requirement whose
> table of criteria has no row is one of those since quire-rs FR-050-AC-90.
