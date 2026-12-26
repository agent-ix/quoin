---
id: FR-272
title: "Report pull request changes against imported and written contracts"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-271"
    type: depends_on
  - target: "ix://agent-ix/quoin/FR-062"
    type: depends_on
  - target: "ix://agent-ix/quire-rs/FR-099"
    type: depends_on
---

# FR-272: Report pull request changes against imported and written contracts

## Description

When a pull request changes an imported contract or a written specification,
Quoin SHALL report the affected contracts, requirements and services to the
reviewer. When the configured actor identifies a coding agent, Quoin SHALL
label the author as an agent. Quoin SHALL apply the same analysis to each author.

## Inputs

Quoin SHALL accept a local Git repository, comparison base and exact head
through `quoin import impact --repo <DIR> --base <COMMIT> --head <COMMIT>`.
When the caller selects `--merge-base`, Quoin SHALL compare the unique common
ancestor of the base and head with the exact head.
The caller MAY set the repository's qualified specification namespace and
supply actor identity and maintainer-configured agent account identifiers.
The written specification source is Markdown under `spec/`. The caller MAY
supply accepted FR-062 export, premises and audit paths for additional
requirement reach.

Quoin SHALL accept the ISO artifact module's `FR`, `NFR`, `StR` and `US`
requirements and the Architecture module's `api_endpoint`, `interface`,
`external_contract` and `data_schema` contracts. Quoin SHALL treat an
Architecture `part` tagged `service` as a service. The Quoin projection
also accepts project-local `contract`, `api_contract`, `service` and
`component` with `object: service`.

A typed record is a Markdown file under `spec/` whose frontmatter has a
`type`. The types named above are the ones Quoin analyses. Every other
type, such as `control`, `queue` or an untagged `part`, is outside the
analysis. When a change adds, removes, edits or renames a record of such
a type, Quoin SHALL name it as not analysed, with its path, type and
comparison side, in a coverage gap, and SHALL report the coverage as
incomplete. A record whose type changes is judged on each side by the type
it has there. An unchanged record of such a type adds no gap. Markdown
without a frontmatter `type` is not a record. A `type` that is not text
names no analysed type, so the same rule applies to it. Quoin SHALL also
report a changed symbolic link or submodule under `spec/` as not analysed,
because it does not read records through either.

Quoin SHALL accept Quire's typed frontmatter `relationships` entries
(`target` and optional `type`, defaulting to `references`) and the
Architecture module's located relationship tables under `Relationships`.
Quoin SHALL accept the ordered columns `Name | Verb | Target | Multiplicity`
with an optional final `Source Multiplicity` column. Quoin SHALL require a
valid target multiplicity and validate any nonempty source multiplicity
against FR-104. A target SHALL be a local artifact
ID or a qualified `ix://` address. Quoin SHALL preserve the declared verb
in its relationship evidence. Quoin SHALL report malformed, unresolvable,
or unsupported declarations as coverage gaps.

## Outputs

Quoin SHALL emit a deterministic versioned JSON report by default or a
Markdown check summary with `--markdown`. Both views SHALL include the
resolved revision pair, attribution, evidence for each reported impact,
and coverage gaps. The comparison SHALL provide a partial result if part
of a successfully resolved revision pair is unavailable. Invalid revision
arguments SHALL yield an error.

## Behavior

- Quoin SHALL compare FR-271 inventories by source identity and normalized
  definition, report confirmed additions, alterations and removals, and
  follow reverse reference reachability on both revisions. When a source
  could not be read or parsed on either side, Quoin SHALL report a gap and
  withhold that source's unconfirmed differences. When a tree read succeeds
  and a source path is absent, Quoin SHALL report that source's removal.
  When a tree is unavailable, Quoin SHALL report indeterminate source presence.
- Quoin SHALL use changed Git paths to select Quire-parsed written artifacts.
  Quoin SHALL use changed line ranges and the Quire FR-099 impact engine to
  collect bound trace ids for changed source symbols. Quoin SHALL resolve
  criterion ids to their declared owner on the matching revision. The bound ids
  of a changed symbol are those that it implements and, for a changed test,
  those that its test tag verifies; each seeds its requirement on the side that
  holds the change. The ids of a
  criteria table stand in its column `ID`, or in the first column in which every
  cell is an id below the id of the requirement. Quoin SHALL
  retain the path, side and reason for each seed, including deleted
  requirements on the base side. Quoin SHALL surface unavailable or unlinked
  inputs as gaps. Quoin SHALL retain the source path, revision and side
  declared by a trace gap. For a gap without a specific source revision,
  Quoin SHALL identify the comparison as the source.
- A Quire finding that only qualifies which tests to run, because Quire
  FR-099 also selects tests, SHALL NOT be a gap.
- A relationship target is in the repository's own namespace when it is a local
  artifact ID or an `ix://<namespace>/` address with the namespace of the
  comparison. Such a target names a typed record under `spec/`, of any type, by
  its ID or its path, with or without a fragment; a criterion of a requirement
  by its ID; or an FR-271 contract record by its path and locator. Quoin SHALL
  resolve an `ix://<namespace>/` address that states none of these as written
  as Quire [FR-026](ix://agent-ix/quire-rs/FR-026) resolves it: the last
  segment of its path is the ID, as in
  `ix://<org>/<repo>/spec/<class>/<ID>`, and a fragment stays with it. An
  address that resolves this way leads to its record as a bare ID does. On each
  revision where it names none of these, Quoin SHALL report a coverage gap with
  the path of the written record and the declared verb and target, also when
  the change does not reach that written record. A target that names a record
  of a type outside the analysis SHALL NOT be a gap. A record that Quoin
  could not read, or whose ID another record repeats, resolves no target. A
  target of another namespace adds no gap by this rule. A change that reaches
  a record whose link Quoin does not follow, such as one to a criterion or to
  another namespace, still reports that link as a coverage gap.
- Quoin SHALL bind the trace marks of changed source with the traceability
  model of the active modules, selected as `quoin matrix` selects it, and
  SHALL NOT keep trace forms of its own. When no such model can be read,
  Quoin SHALL report each changed source file as a coverage gap. C and C++
  source includes the files `.c`, `.cc`, `.cpp`, `.cxx`, `.h`, `.hh`, `.hpp`
  and `.hxx`.
- Quoin SHALL account for every changed file. Each is one of these:
  - **analysed:** a written artifact, a contract source of FR-271, or source code
    that the Quire engine compares;
  - **a coverage gap** with its path, when Quoin did not read it or does not
    analyse it. This is the answer for every extension that is not named here,
    for a file without one, and for a symbolic link or submodule;
    A source file outside the trace scope of the project is such a gap: one
    that the source walk of `quoin matrix` leaves out, as under a
    `source_exclude` glob of the trace model, or one of a project nested below
    the repository root (FR-030-AC-81). On the revision where a file is
    outside, Quoin SHALL NOT bind its marks to a requirement of this
    repository, and the gap SHALL state why the file is outside. The walk leaves
    out hidden paths and the paths that an ignore file of that revision, at the
    repository root or in a folder above the file, ignores;
  - **set aside:** a file that can carry neither a contract nor a trace marker.
    These are images, fonts, audio and video, style sheets, lock files, Markdown,
    reStructuredText and AsciiDoc text, licence and ignore files, TOML, INI and
    properties settings, and a JSON or YAML file that Quoin read and that holds no
    contract. The report names each path, and the summary gives their number. A
    contract in a format that Quoin does not support is a gap, not such a file
    (FR-271).
  Quoin SHALL report complete coverage only when there is no gap.
- Quoin SHALL use repository-qualified written artifact identities and
  explicit, revision-matched links to find written contracts and services,
  and any linked native records. Quoin SHALL use accepted FR-062 inputs
  for further requirement reach when supplied. Quoin SHALL preserve
  unresolved links and SHALL NOT infer a binding from a shared name.
- Quoin SHALL provide a consumer GitHub workflow example that reads PR
  event actor data against maintainer-controlled agent account identifiers
  and runs a trusted Quoin executable using read-only permissions.
  When actor evidence is insufficient, Quoin SHALL show unknown attribution.
  Quoin SHALL display coverage gaps in the check summary. The check SHALL
  report impact and coverage only.

## Dependencies

FR-272 uses the FR-271 inventory, Quire
[FR-099](ix://agent-ix/quire-rs/FR-099) source impact, and optional
FR-062 evidence graph inputs. The ISO types come from
[`spec-artifacts-iso`](https://github.com/agent-ix/spec-artifacts-iso),
the Architecture types come from
[`spec-objects-architecture`](https://github.com/agent-ix/spec-objects-architecture).
Quire [FR-037](ix://agent-ix/quire-rs/FR-037) owns the frontmatter
relationship form. Quoin FR-104 and Quire
[FR-076](ix://agent-ix/quire-rs/FR-076) own the located relationship table
form.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-272-AC-1 | With only an OpenAPI file in the two revisions, the check summary reports the changed endpoint and declared service without listing an untouched operation or inventing a requirement. Configured agent and ordinary authors receive identical impact with distinct attribution; absent actor evidence is unknown. | Test |
| FR-272-AC-2 | An edit to a shared local definition reports its dependent operations. A malformed source in the head yields a gap without removing its base records; a separate source confirmed absent still reports removal. | Test |
| FR-272-AC-3 | With identical native inventories, a changed traced symbol, a changed written requirement and a removed written requirement each report their linked requirement, contract and service at the relevant revision, retaining path and reason. The written route recognizes a standard Architecture endpoint and its typed relationships. | Test |
| FR-272-AC-4 | An optional accepted FR-062 input expands the requirement results; unavailable and unlinked evidence remains visible and an unbound artifact with the same name supplies no relationship. A trace gap for a deleted symbol names the base revision and source path, and a changed unsupported Architecture kind produces a coverage gap. | Test |
| FR-272-AC-5 | The documented GitHub check displays the report as a job summary from the trusted native command and supplies the base, head and author data via GitHub's pull request event. | Inspection |
| FR-272-AC-6 | A commit that changes only a record of a type outside the analysis, such as a control, reports incomplete coverage and names the record's path, type and side in the JSON report and the Markdown summary. Adding, removing and renaming such a record, and changing a record's type to or from it, name the matching side. An unchanged record of such a type and Markdown without a `type` add no gap. A changed symbolic link or submodule under `spec/` is named too. | Test |
| FR-272-AC-7 | A change of a file with the extension `.jsx`, `.mjs`, `.kt`, `.rb` or `.swift`, one with an unknown extension, one with none, a changed symbolic link outside `spec/`, and a changed JSON or YAML file that cannot be read each give incomplete coverage and a gap with the path, as `.cpp` and `.ts` do. | Test |
| FR-272-AC-8 | A change of only an image, a lock file, a README and a settings file gives complete coverage; the JSON report names the four paths in `set_aside` and the Markdown summary gives their number. Without such a file the summary has no line about it and `set_aside` is empty. | Test |
| FR-272-AC-9 | An operation whose `default` response uses a changed schema is reported as affected. | Test |
| FR-272-AC-10 | A changed contract in a format or dialect that Quoin does not support gives incomplete coverage and a gap with its path, and is not set aside. A changed symbol that implements a criterion reports its requirement also when the criteria table has another heading than `ID` over the ids. | Test |
| FR-272-AC-11 | A changed Rust test, under a model that declares no test tag form, gives no trace gap. | Test |
| FR-272-AC-12 | A requirement link in this repository's namespace that names no record and no contract gives incomplete coverage and a gap with the written record's path and the target, on each revision where it names none: on both sides, at the head alone when the change removes the endpoint, and at the base alone when the change adds it. This holds for a misspelled contract address, a misspelled ID of a written record, a contract path with another letter case in its extension and a contract path without a `#`. A link that names a record, one of a type outside the analysis included, and a link of another namespace add no such gap. A link of the form `ix://<org>/<repo>/spec/<class>/<ID>` resolves by its last segment: it reaches the requirement from a change of the record it names and adds no gap, and with a misspelled ID it is a gap. | Test |
| FR-272-AC-13 | A change of a C++ function that carries the `IX_IMPLEMENTS` mark of the active modules reports the requirement that `quoin matrix` binds it to, in a source file, in a header with an export macro and as a class member in a namespace. A mark that does not bind keeps its trace gap. Without a readable traceability model, a changed source file is a coverage gap. A changed, marked file that a `source_exclude` glob of the trace model leaves out, one in a hidden folder, one that a `.gitignore` of the revision ignores although Git tracks it, or one of a nested project, reports no requirement of this repository and is a coverage gap that states why, while a marked file in scope still reports its requirement. | Test |
| FR-272-AC-14 | A change inside the body of a test that the test tag form of the active modules binds to a criterion, a C++ `TEST` with `IX_TRACE` or a Rust test with `#[trace]`, reports that criterion's requirement with the test and the id it verifies, beside the requirement that a changed class member implements. Every mark on a changed symbol either names its requirement or is a trace gap with the mark and the reason: the revision of that side does not hold the id as written (a requirement or criterion that the head removes, another spelling, an id of another repository), or the mark binds nothing on that symbol (an implements mark on a test, a test tag on code that the changed files do not make a test). What Quire binds is a mark. Anything else that an `implements` or a test tag form of the active modules reads is a mark only if both hold. (1) It stands where a mark stands: in an attribute, decorator, annotation, macro or tag call that Quire lists for the symbol, or in a comment attached to it. Text in the body, a string literal or a comment of another item is no mark. (2) Its argument is an id: it holds a kind that starts with a capital and its number after a hyphen (`FR-001-AC-1`, `CODE-R11`, `FSpec-FR-001`), it is an `interface_<number>` ID, or it differs from an ID of either revision only in letter case, separators and numbers (`fr_7_ac_2`). The name of a tracing span, as in `#[trace(name = "load page")]`, is no mark. A Unity test that another changed file registers with `RUN_TEST` is a test. No mark leaves a report complete with nothing said about it. | Test |
