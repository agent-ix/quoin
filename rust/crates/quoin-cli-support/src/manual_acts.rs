// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Host admission of the signed manual records (FR-116): an Inspection
//! attestation or a waiver is admitted through the commit that introduced its
//! exact bytes, verified by Engineering Assurance `signature-verify` under the
//! host's allowed-signers file, whose principals are the organization owners. An
//! attestation of [`SIGNED_INSPECTION_PROTOCOL`] is admitted through the Signet
//! response beside it instead.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

use ix_trace_rs::implements;
use quoin_evidence::observation::Tool;
use quoin_evidence::qualify::manual::{
    AdmittedInspection, AdmittedWaiver, CiNotApplicable, Finding, HeldInspection,
    INSPECTION_PROTOCOL, InspectedTarget, InspectionAttestation, SIGNED_INSPECTION_PROTOCOL,
    Signed, SignedInspection, Signer, WAIVER_PROTOCOL, Waiver,
};
use quoin_store::trusted_git::{Content, Untracked, holds, is_work_tree_root, matches_head};

use crate::analysis_evidence::{
    SignatureVerifier, admitted_signer, git, introducing_commit, valid_object_id,
};
use crate::signed_response::{Evaluation, NO_ENROLLMENT, OUTSIDE_WINDOW, SignedResponses};

/// Where the store holds Inspection attestations.
pub(crate) const INSPECTIONS_DIR: &str = "spec/evidence/inspections";
/// What the file name of a signed response adds to that of its attestation.
const RESPONSE_SUFFIX: &str = ".signet";
/// What a checkout without its whole history says about a signed record.
const INCOMPLETE_HISTORY: &str = "the checkout does not hold the whole history of the repository; fetch it with `git fetch --unshallow`, or with `fetch-depth: 0` in a workflow";
/// Where the store holds waivers.
const WAIVERS_DIR: &str = "spec/evidence/waivers";

/// A repository-relative path that stays inside the repository.
pub(crate) fn relative(path: &str) -> bool {
    !path.is_empty()
        && !path.contains(['\0', '\\', '\n'])
        && Path::new(path)
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn json(path: &str) -> bool {
    Path::new(path).extension() == Some("json".as_ref())
}

fn run_git(repo: &str, arguments: &[&str]) -> Result<std::process::Output, String> {
    git(repo, arguments).map_err(|error| format!("cannot run git: {error}"))
}

/// The bytes `revision` holds at `file`, when it holds the file.
pub(crate) fn held(repo: &str, revision: &str, file: &str) -> Result<Option<Vec<u8>>, String> {
    let output = run_git(
        repo,
        &["show", "--end-of-options", &format!("{revision}:./{file}")],
    )?;
    Ok(output.status.success().then_some(output.stdout))
}

/// Whether the checkout is a work tree root with its whole history. A shallow
/// one cannot show who introduced or removed a record, and a subdirectory or a
/// moved work tree is not the repository asked about, so neither admits anybody.
pub(crate) fn complete_history(repo: &str) -> bool {
    is_work_tree_root(Path::new(repo))
        && git(repo, &["rev-parse", "--is-shallow-repository"])
            .is_ok_and(|output| output.status.success() && output.stdout.starts_with(b"false"))
}

/// Each file a commit of the first-parent history removed or rewrote in
/// `directory`, newest first, as the commit and the path.
fn removals(repo: &str, directory: &str) -> Result<Vec<(String, String)>, String> {
    let log = run_git(
        repo,
        &[
            "-c",
            "core.quotePath=false",
            "log",
            "--first-parent",
            "--no-renames",
            "--diff-filter=DMT",
            "--relative",
            "--name-only",
            "--format=commit %H",
            "--",
            directory,
        ],
    )?;
    let mut removed = Vec::new();
    // Outside a git repository, or before its first commit, nothing is removed.
    if !log.status.success() {
        return Ok(removed);
    }
    let mut commit = "";
    let text = String::from_utf8_lossy(&log.stdout);
    for line in text.lines() {
        if let Some(id) = line.strip_prefix("commit ") {
            commit = id;
        } else if !line.is_empty() {
            removed.push((commit.to_owned(), line.to_owned()));
        }
    }
    Ok(removed)
}

/// Whether an admitted signer made `commit`.
fn made_by_admitted_signer(repo: &str, commit: &str, verifier: &SignatureVerifier) -> bool {
    matches!(
        admitted_signer(repo, commit, verifier),
        Signer::Admitted { .. }
    )
}

/// A signed record that a later commit removed or rewrote refuses the read
/// unless an admitted signer made that commit: otherwise anyone could drop a
/// revocation or a failing record and let an older one govern again. A record
/// whose exact bytes are back at HEAD is not removed. The commit that introduced
/// a signed attestation admits nobody, so [`removed_pairs`] judges those.
#[implements("FR-093-AC-10", "FR-116-AC-21")]
fn refuse_unadmitted_removals(
    repo: &str,
    directory: &str,
    verifier: &SignatureVerifier,
) -> Result<(), String> {
    let mut judged = BTreeSet::new();
    // Newest first: the latest removal of a record's bytes is the one judged.
    for (commit, line) in removals(repo, directory)? {
        if !json(&line) {
            continue;
        }
        let removed = held(repo, &format!("{commit}^1"), &line)?
            .ok_or_else(|| format!("cannot read {line} as it was before commit {commit}"))?;
        if !judged.insert((line.clone(), removed.clone()))
            || held(repo, "HEAD", &line)?.as_ref() == Some(&removed)
            || is_signed_attestation(&line, &removed)
        {
            continue;
        }
        let was_signed = introducing_commit(repo, &[(line.clone(), &removed)])
            .is_some_and(|introduced| made_by_admitted_signer(repo, &introduced, verifier));
        if was_signed && !made_by_admitted_signer(repo, &commit, verifier) {
            return Err(format!(
                "{line}: commit {commit} removed or rewrote a signed record without an admitted signature; restore it, or remove it in an owner-signed commit"
            ));
        }
    }
    Ok(())
}

/// The `*.json` files the checkout holds in one store directory.
fn on_disk(repo: &str, directory: &str) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut found = BTreeMap::new();
    match std::fs::read_dir(Path::new(repo).join(directory)) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry.map_err(|error| format!("cannot list {directory}: {error}"))?;
                let name = entry
                    .file_name()
                    .into_string()
                    .map_err(|_| format!("{directory} holds a file name that is not UTF-8"))?;
                if json(&name) {
                    let file = format!("{directory}/{name}");
                    let bytes = std::fs::read(entry.path())
                        .map_err(|error| format!("cannot read {file}: {error}"))?;
                    found.insert(file, bytes);
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("cannot list {directory}: {error}")),
    }
    Ok(found)
}

/// Every `*.json` file of one store directory, with its bytes. The caller does
/// not choose which are judged: a file the checked-out commit holds that is
/// missing or edited, or a signed record removed without an admitted signature,
/// is refused, so none can be dropped from a read. A committed file is read as
/// its committed bytes, so a checkout that converted its line endings still
/// attributes it. A host without git has no commit to compare with and reads
/// the files on disk.
#[implements("FR-116-AC-22")]
pub(crate) fn discover(
    repo: &str,
    directory: &str,
    verifier: Option<&SignatureVerifier>,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    if let Some(verifier) = verifier.filter(|_| complete_history(repo)) {
        refuse_unadmitted_removals(repo, directory, verifier)?;
    }
    let mut found = on_disk(repo, directory)?;
    // Without git no commit can be read, so the records are the files on disk
    // and none of them is attributed or admitted.
    for file in committed_files(repo, directory)? {
        if json(&file) {
            let committed = held(repo, "HEAD", &file)?
                .ok_or_else(|| format!("cannot read the committed {file}"))?;
            if !found.contains_key(&file) || !holds(Path::new(repo), &file, &committed) {
                return Err(missing_or_edited(&file));
            }
            found.insert(file, committed);
        }
    }
    Ok(found.into_iter().collect())
}

fn missing_or_edited(file: &str) -> String {
    format!("{file} is committed at HEAD but missing or edited in the checkout")
}

/// The files the checked-out commit holds in one store directory: none outside a
/// git repository and on a host without git.
fn committed_files(repo: &str, directory: &str) -> Result<BTreeSet<String>, String> {
    let listed = git(
        repo,
        &[
            "ls-tree",
            "-z",
            "--name-only",
            "HEAD",
            "--",
            &format!("{directory}/"),
        ],
    );
    let listed = match listed {
        Ok(listed) => listed,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(error) => return Err(format!("cannot run git: {error}")),
    };
    if !listed.status.success() {
        return Ok(BTreeSet::new());
    }
    Ok(String::from_utf8_lossy(&listed.stdout)
        .split_terminator('\0')
        .map(str::to_owned)
        .collect())
}

/// The protocol a record states and the whole value, for a record that may not
/// have this build's shape.
#[implements("FR-116-AC-2", "FR-116-AC-17")]
pub(crate) fn stated(file: &str, bytes: &[u8]) -> Result<(String, serde_json::Value), String> {
    let value = quoin_store::parse_external(bytes)
        .map_err(|error| format!("cannot parse {file}: {error}"))?;
    let protocol = value
        .get("protocol")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    Ok((protocol, value))
}

fn sign<T>(
    repo: &str,
    file: &str,
    bytes: &[u8],
    verifier: Option<&SignatureVerifier>,
    record: T,
) -> Signed<T> {
    let commit = introducing_commit(repo, &[(file.to_owned(), bytes)]);
    let signer = match (&commit, verifier) {
        (None, _) => {
            Signer::Unavailable("no commit introduced the record with these exact bytes".to_owned())
        }
        (Some(_), None) => Signer::Unavailable("no signature verifier is configured".to_owned()),
        (Some(_), Some(_)) if !complete_history(repo) => {
            Signer::Unavailable(INCOMPLETE_HISTORY.to_owned())
        }
        (Some(commit), Some(verifier)) => admitted_signer(repo, commit, verifier),
    };
    Signed {
        file: file.to_owned(),
        commit,
        signer,
        record,
    }
}

/// Whether every material path existed at `performed` and is unchanged at
/// `head` and in the work tree; `None` when that cannot be established.
#[implements("FR-116-AC-22")]
pub(crate) fn material_unchanged(
    repo: &str,
    performed: &str,
    head: &str,
    material: &[String],
) -> Option<bool> {
    if material.is_empty() {
        return None;
    }
    let mut unchanged = true;
    let mut literals = Vec::new();
    for path in material {
        if !relative(path) {
            return None;
        }
        // A path absent at the performed revision would compare equal to
        // itself and prove nothing.
        let present = git(repo, &["cat-file", "-e", &format!("{performed}:{path}")]).ok()?;
        if !present.status.success() {
            return None;
        }
        let literal = format!(":(literal){path}");
        let difference = git(
            repo,
            &[
                "diff",
                "--quiet",
                "--no-ext-diff",
                "--no-textconv",
                "--ignore-submodules=none",
                "--end-of-options",
                performed,
                head,
                "--",
                &literal,
            ],
        )
        .ok()?;
        match difference.status.code() {
            Some(0) => {}
            Some(1) => unchanged = false,
            _ => return None,
        }
        literals.push(literal);
    }
    // What the checkout holds beyond its HEAD was not inspected either. An
    // inspection covers exact bytes, so a converted line ending is a change.
    let literals = literals.iter().map(String::as_str).collect::<Vec<_>>();
    let checked_out = matches_head(
        Path::new(repo),
        &literals,
        Untracked::MustBeIgnored,
        Content::Exact,
    )?;
    Some(unchanged && checked_out)
}

/// An attestation of a protocol this build does not read keeps only the
/// targets it names, which the qualifier then reports as unevaluated.
fn unread_attestation(protocol: String, value: &serde_json::Value) -> InspectionAttestation {
    InspectionAttestation {
        protocol,
        targets: value
            .get("targets")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|entry| serde_json::from_value(entry.get("target")?.clone()).ok())
            .map(|target| InspectedTarget {
                target,
                material: Vec::new(),
                questions: Vec::new(),
            })
            .collect(),
        procedure: String::new(),
        recording_tool: Tool {
            name: String::new(),
            version: String::new(),
        },
        ci_not_applicable_reason: CiNotApplicable::RequiresHumanJudgement,
    }
}

/// Read every Inspection attestation in the store and admit those that need no
/// signed response.
#[implements("FR-116-AC-2")]
pub(crate) fn inspections(
    repo: &str,
    verifier: Option<&SignatureVerifier>,
    selected_head: Option<&str>,
) -> Result<Vec<AdmittedInspection>, String> {
    let reader = Reader {
        repo,
        responses: None,
        selected_head,
    };
    reader.read(verifier).map(|read| read.admitted)
}

/// The Inspection attestations of a store.
#[derive(Default)]
pub(crate) struct ReadInspections {
    /// Every attestation, with what the host established about it.
    pub(crate) admitted: Vec<AdmittedInspection>,
    /// The targets that a failing signed attestation holds.
    pub(crate) held: Vec<HeldInspection>,
}

/// One read of the Inspection attestations of a repository.
pub(crate) struct Reader<'a> {
    /// The repository.
    pub(crate) repo: &'a str,
    /// The receiver's trust in signed responses.
    pub(crate) responses: Option<&'a SignedResponses>,
    /// The checked-out commit.
    pub(crate) selected_head: Option<&'a str>,
}

impl Reader<'_> {
    /// Read and admit every Inspection attestation in the store.
    #[implements("FR-116-AC-2", "FR-116-AC-29")]
    pub(crate) fn read(
        &self,
        verifier: Option<&SignatureVerifier>,
    ) -> Result<ReadInspections, String> {
        let found = discover(self.repo, INSPECTIONS_DIR, verifier)?;
        let committed = committed_files(self.repo, INSPECTIONS_DIR)?;
        self.refuse_changed_responses(&committed)?;
        let mut read = ReadInspections::default();
        if let Some(verifier) = verifier.filter(|_| complete_history(self.repo)) {
            read.held = self.removed_pairs(verifier)?;
        }
        for (file, bytes) in found {
            let (protocol, value) = stated(&file, &bytes)?;
            if protocol == SIGNED_INSPECTION_PROTOCOL {
                let record = signed_inspection(&file, value)?;
                let (admitted, held) = self.signed(&file, &bytes, record, &committed)?;
                read.admitted.push(admitted);
                read.held.extend(held);
                continue;
            }
            let record = attestation_record(&file, &bytes)?;
            let signed = sign(self.repo, &file, &bytes, verifier, record);
            let material_current = signed
                .record
                .targets
                .iter()
                .map(|target| {
                    material_unchanged(
                        self.repo,
                        signed.commit.as_deref()?,
                        self.selected_head?,
                        &target.material,
                    )
                })
                .collect();
            read.admitted.push(AdmittedInspection {
                signed,
                material_current,
            });
        }
        Ok(read)
    }

    /// A response that the checked-out commit holds and the checkout does not is
    /// refused as an attestation is: without it a failing record would count as
    /// unsigned.
    #[implements("FR-116-AC-35")]
    fn refuse_changed_responses(&self, committed: &BTreeSet<String>) -> Result<(), String> {
        for file in committed {
            if file.ends_with(RESPONSE_SUFFIX) {
                let bytes = held(self.repo, "HEAD", file)?
                    .ok_or_else(|| format!("cannot read the committed {file}"))?;
                if !holds(Path::new(self.repo), file, &bytes) {
                    return Err(missing_or_edited(file));
                }
            }
        }
        Ok(())
    }

    /// Admit one attestation through the response the checked-out commit holds
    /// beside it, and say whether it holds its target.
    #[implements("FR-116-AC-29", "FR-116-AC-30", "FR-116-AC-32")]
    fn signed(
        &self,
        file: &str,
        bytes: &[u8],
        record: SignedInspection,
        committed: &BTreeSet<String>,
    ) -> Result<(AdmittedInspection, Option<HeldInspection>), String> {
        let beside = format!("{file}{RESPONSE_SUFFIX}");
        let mut held_target = None;
        let mut material_current = None;
        let signer = if !committed.contains(file) {
            Signer::Unavailable("the attestation is not committed at HEAD".to_owned())
        } else if !committed.contains(&beside) {
            Signer::Unavailable("no signed response is committed beside the attestation".to_owned())
        } else {
            let response = held(self.repo, "HEAD", &beside)?
                .ok_or_else(|| format!("cannot read the committed {beside}"))?;
            let evaluation = self.evaluation(file, bytes, &record, &response);
            material_current = self.current(&record);
            held_target = hold(file, &record, &evaluation, material_current);
            evaluation.signer()
        };
        let commit =
            valid_object_id(&record.performed_revision).then(|| record.performed_revision.clone());
        let admitted = AdmittedInspection {
            material_current: vec![material_current; record.targets.len()],
            signed: Signed {
                file: file.to_owned(),
                commit,
                signer,
                record: record.into_attestation(),
            },
        };
        Ok((admitted, held_target))
    }

    fn evaluation(
        &self,
        file: &str,
        bytes: &[u8],
        record: &SignedInspection,
        response: &[u8],
    ) -> Evaluation {
        if !complete_history(self.repo) {
            return Evaluation::Unevaluated(INCOMPLETE_HISTORY.to_owned());
        }
        match (self.responses, record.target()) {
            (Some(responses), Some(target)) => responses.evaluate(file, bytes, target, response),
            _ => Evaluation::Unevaluated(NO_ENROLLMENT.to_owned()),
        }
    }

    /// Whether the material is unchanged since the revision the signer stated.
    /// Only a commit in the history of the checked-out one can be compared: a
    /// squash merge drops the commits of its branch.
    #[implements("FR-116-AC-32")]
    fn current(&self, record: &SignedInspection) -> Option<bool> {
        let (revision, head) = (&record.performed_revision, self.selected_head?);
        if !is_ancestor(self.repo, revision, head) {
            return None;
        }
        material_unchanged(self.repo, revision, head, &record.target()?.material)
    }

    /// The commits that carry signed attestations are unsigned, so a removal is
    /// judged by the pair it removed: each attestation and response that stood
    /// together on the first-parent history. Judging one file at a time would
    /// miss a pair removed at once and then added and removed file by file.
    #[implements("FR-116-AC-35")]
    fn removed_pairs(&self, verifier: &SignatureVerifier) -> Result<Vec<HeldInspection>, String> {
        let mut judged = BTreeSet::new();
        let mut holding = Vec::new();
        for (commit, line) in removals(self.repo, INSPECTIONS_DIR)? {
            let file = line.strip_suffix(RESPONSE_SUFFIX).unwrap_or(&line);
            if !json(file) {
                continue;
            }
            let beside = format!("{file}{RESPONSE_SUFFIX}");
            let at = |revision: &str| -> Result<Option<(Vec<u8>, Vec<u8>)>, String> {
                let attestation = held(self.repo, revision, file)?;
                Ok(attestation.zip(held(self.repo, revision, &beside)?))
            };
            let Some(pair) = at(&format!("{commit}^1"))? else {
                continue;
            };
            if !judged.insert((file.to_owned(), pair.clone()))
                || at("HEAD")?.as_ref() == Some(&pair)
            {
                continue;
            }
            let (bytes, response) = pair;
            // A file that is no signed attestation has no signed pair.
            let Some(record) = stated(file, &bytes)
                .ok()
                .filter(|(protocol, _)| protocol == SIGNED_INSPECTION_PROTOCOL)
                .and_then(|(_, value)| signed_inspection(file, value).ok())
            else {
                continue;
            };
            let evaluation = self.evaluation(file, &bytes, &record, &response);
            let approved = matches!(
                evaluation,
                Evaluation::Admitted { .. } | Evaluation::OutsideWindow
            );
            let held_target = hold(file, &record, &evaluation, self.current(&record));
            if !(approved || held_target.is_some())
                || made_by_admitted_signer(self.repo, &commit, verifier)
            {
                continue;
            }
            if approved {
                return Err(format!(
                    "{file}: commit {commit} removed or rewrote a signed attestation or its response without an admitted signature; restore both files, or remove them in an owner-signed commit"
                ));
            }
            holding.extend(held_target.map(|held_target| HeldInspection {
                reason: format!(
                    "commit {commit} removed it without an admitted signature, and {}",
                    held_target.reason
                ),
                ..held_target
            }));
        }
        Ok(holding)
    }
}

/// Whether `revision` is the full id of a commit in the history of `head`.
pub(crate) fn is_ancestor(repo: &str, revision: &str, head: &str) -> bool {
    valid_object_id(revision)
        && git(repo, &["merge-base", "--is-ancestor", revision, head])
            .is_ok_and(|output| output.status.success())
}

/// A failing attestation keeps its target from passing while the host cannot
/// show that the failure does not count: an expiry, a missing tool or a lost
/// commit must not bring an older pass back. A material change does show it.
#[implements("FR-116-AC-34")]
fn hold(
    file: &str,
    record: &SignedInspection,
    evaluation: &Evaluation,
    material_current: Option<bool>,
) -> Option<HeldInspection> {
    let target = record
        .target()
        .filter(|target| target.result() == Finding::Fail)?;
    let reason = match evaluation {
        _ if material_current == Some(false) => return None,
        Evaluation::Unevaluated(reason) => reason.clone(),
        Evaluation::OutsideWindow => OUTSIDE_WINDOW.to_owned(),
        Evaluation::Admitted { .. } if material_current.is_none() => format!(
            "its signed revision {} cannot be compared with the selected HEAD",
            record.performed_revision
        ),
        Evaluation::Admitted { .. } | Evaluation::Rejected(_) => return None,
    };
    Some(HeldInspection {
        file: file.to_owned(),
        target: target.target.clone(),
        reason,
    })
}

/// Read and admit every waiver in the store. A waiver of a protocol this build
/// does not read that names no target concerns no obligation.
#[implements("FR-116-AC-17")]
pub(crate) fn waivers(
    repo: &str,
    verifier: Option<&SignatureVerifier>,
) -> Result<Vec<AdmittedWaiver>, String> {
    let mut waivers = Vec::new();
    for (file, bytes) in discover(repo, WAIVERS_DIR, verifier)? {
        if let Some(record) = waiver_record(&file, &bytes)? {
            waivers.push(sign(repo, &file, &bytes, verifier, record));
        }
    }
    Ok(waivers)
}

fn is_signed_attestation(file: &str, bytes: &[u8]) -> bool {
    stated(file, bytes).is_ok_and(|(protocol, _)| protocol == SIGNED_INSPECTION_PROTOCOL)
}

/// The [`SIGNED_INSPECTION_PROTOCOL`] attestation a file states. The text its
/// signer saw names one target, so it states exactly one.
pub(crate) fn signed_inspection(
    file: &str,
    value: serde_json::Value,
) -> Result<SignedInspection, String> {
    let record: SignedInspection = serde_json::from_value(value)
        .map_err(|error| format!("cannot parse inspection attestation {file}: {error}"))?;
    if record.target().is_none() {
        return Err(format!(
            "inspection attestation {file} needs exactly one target"
        ));
    }
    Ok(record)
}

/// The Inspection attestation a file states.
fn attestation_record(file: &str, bytes: &[u8]) -> Result<InspectionAttestation, String> {
    let (protocol, value) = stated(file, bytes)?;
    if protocol == INSPECTION_PROTOCOL {
        serde_json::from_value(value)
            .map_err(|error| format!("cannot parse inspection attestation {file}: {error}"))
    } else if protocol == SIGNED_INSPECTION_PROTOCOL {
        signed_inspection(file, value).map(SignedInspection::into_attestation)
    } else {
        Ok(unread_attestation(protocol, &value))
    }
}

/// The waiver a file states, or `None` when it concerns no obligation.
fn waiver_record(file: &str, bytes: &[u8]) -> Result<Option<Waiver>, String> {
    let (protocol, value) = stated(file, bytes)?;
    if protocol == WAIVER_PROTOCOL {
        let record: Waiver = serde_json::from_value(value)
            .map_err(|error| format!("cannot parse waiver {file}: {error}"))?;
        if record.target.id != record.obligation
            || record.approval_ref.is_empty()
            || record.reason.is_empty()
        {
            return Err(format!(
                "waiver {file} needs a matching target, an approval_ref and a reason"
            ));
        }
        return Ok(Some(record));
    }
    let Some(target) = value.get("target").and_then(|target| {
        serde_json::from_value::<quoin_quire_types::TargetLocus>(target.clone()).ok()
    }) else {
        return Ok(None);
    };
    Ok(Some(Waiver {
        protocol,
        obligation: target.id.clone(),
        target,
        approval_ref: String::new(),
        reason: String::new(),
    }))
}

/// A record read from disk alone: no commit is looked for, so nobody signed it.
fn unattributed<T>(file: String, record: T) -> Signed<T> {
    Signed {
        file,
        commit: None,
        signer: Signer::Unavailable("git history is not read".to_owned()),
        record,
    }
}

/// The Inspection attestations and waivers the checkout holds, read without
/// git: none is admitted and no material currency is established.
#[implements("FR-166-AC-2")]
pub(crate) fn records_on_disk(
    repo: &str,
) -> Result<(Vec<AdmittedInspection>, Vec<AdmittedWaiver>), String> {
    let mut inspections = Vec::new();
    for (file, bytes) in on_disk(repo, INSPECTIONS_DIR)? {
        let record = attestation_record(&file, &bytes)?;
        inspections.push(AdmittedInspection {
            material_current: vec![None; record.targets.len()],
            signed: unattributed(file, record),
        });
    }
    let mut waivers = Vec::new();
    for (file, bytes) in on_disk(repo, WAIVERS_DIR)? {
        if let Some(record) = waiver_record(&file, &bytes)? {
            waivers.push(unattributed(file, record));
        }
    }
    Ok((inspections, waivers))
}

#[cfg(all(test, unix))]
mod signed_tests;

#[cfg(all(test, unix))]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "test fixtures may panic"
)]
mod tests {
    use super::{
        Signer, complete_history, discover, inspections, material_unchanged, records_on_disk,
        waivers,
    };
    use crate::analysis_evidence::{SignatureVerifier, git, introducing_commit};
    use ix_trace_rs::trace;
    use serde_json::json;
    use std::fs;
    use std::path::Path;

    const FILE: &str = "spec/evidence/inspections/a.json";
    const MATERIAL: &str = "ci.yml";

    fn run_git(repo: &Path, arguments: &[&str]) -> String {
        let output = git(repo.to_str().expect("path"), arguments).expect("git runs");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .expect("UTF-8")
            .trim()
            .to_owned()
    }

    fn commit(repo: &Path, message: &str) -> String {
        run_git(repo, &["add", "-A", "--", "spec", MATERIAL]);
        run_git(repo, &["commit", "-q", "-m", message]);
        run_git(repo, &["rev-parse", "HEAD"])
    }

    fn repository(record: &serde_json::Value, file: &str) -> (tempfile::TempDir, String) {
        let repo = tempfile::tempdir().expect("repository");
        run_git(repo.path(), &["init", "-q"]);
        run_git(repo.path(), &["config", "user.name", "manual act test"]);
        run_git(repo.path(), &["config", "user.email", "m@example.invalid"]);
        run_git(repo.path(), &["config", "commit.gpgsign", "false"]);
        fs::create_dir_all(repo.path().join(file).parent().expect("parent")).expect("directory");
        fs::write(repo.path().join(file), record.to_string()).expect("record");
        fs::write(repo.path().join(MATERIAL), "before\n").expect("material");
        let head = commit(repo.path(), "add record");
        (repo, head)
    }

    /// A verifier reporting `status` for `commit`, signed by `principal`.
    fn verifier(directory: &Path, commit: &str, status: &str) -> SignatureVerifier {
        let result = json!({
            "protocol": "engineering-assurance.signature-verify-result/v1",
            "kind": "commit",
            "status": status,
            "verified_commit_id": commit,
            "signer": {"mapping": "mapped", "principal": "owner@example.invalid"},
        });
        let executable = directory.join("engineering-assurance");
        quoin_test_support::write_script(
            &executable,
            format!("#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'engineering-assurance 0.10.1'; exit 0; fi\ncat >/dev/null\nprintf '%s\\n' '{result}'\n").as_bytes(),
        )
        .expect("verifier");
        let allowed_signers = directory.join("allowed_signers");
        fs::write(&allowed_signers, "fixture\n").expect("allowed signers");
        SignatureVerifier {
            executable,
            allowed_signers,
            gitsign: None,
            staged: None,
        }
    }

    /// A verifier that finds a valid owner signature on exactly the commits
    /// whose subject starts with `owner`.
    fn by_subject(directory: &Path, repo: &Path) -> SignatureVerifier {
        let signed = |status: &str| {
            format!(
                "printf '{{\"protocol\":\"engineering-assurance.signature-verify-result/v1\",\"kind\":\"commit\",\"status\":\"{status}\",\"verified_commit_id\":\"%s\",\"signer\":{{\"mapping\":\"mapped\",\"principal\":\"owner@example.invalid\"}}}}\\n' \"$rev\""
            )
        };
        let executable = directory.join("engineering-assurance");
        quoin_test_support::write_script(
            &executable,
            format!(
                "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'engineering-assurance 0.10.1'; exit 0; fi\nrev=$(sed -n 's/.*\"revision\":\"\\([0-9a-f]*\\)\".*/\\1/p')\ncase \"$(git -C '{}' log -1 --format=%s \"$rev\")\" in\nowner*) {};;\n*) {};;\nesac\n",
                repo.display(),
                signed("signed_valid"),
                signed("unsigned"),
            )
            .as_bytes(),
        )
        .expect("verifier");
        let allowed_signers = directory.join("allowed_signers");
        fs::write(&allowed_signers, "fixture\n").expect("allowed signers");
        SignatureVerifier {
            executable,
            allowed_signers,
            gitsign: None,
            staged: None,
        }
    }

    /// A signed revocation or failing record cannot be dropped or rewritten by a
    /// commit no owner signed.
    #[trace("FR-093-AC-10", "FR-116-AC-21")]
    #[test]
    fn removing_a_signed_record_needs_a_signed_commit() {
        for directory in [
            "spec/evidence/trust",
            "spec/evidence/inspections",
            "spec/evidence/waivers",
        ] {
            let file = format!("{directory}/revocation.json");
            let (repo, _) = repository(&json!({"kept": true}), &format!("{directory}/kept.json"));
            let tools = tempfile::tempdir().expect("tools");
            let verifier = by_subject(tools.path(), repo.path());
            let path = repo.path().to_str().expect("path");
            let write = |content: &str, message: &str| {
                fs::write(repo.path().join(&file), content).expect("write");
                commit(repo.path(), message);
            };
            let remove = |message: &str| {
                fs::remove_file(repo.path().join(&file)).expect("remove");
                commit(repo.path(), message);
            };
            let read = || discover(path, directory, Some(&verifier));

            // A record nobody signed may be removed by anybody.
            let draft = repo.path().join(format!("{directory}/draft.json"));
            fs::write(&draft, "{}").expect("draft");
            commit(repo.path(), "draft");
            fs::remove_file(&draft).expect("remove draft");
            commit(repo.path(), "drop the draft");
            assert_eq!(read().expect("draft").len(), 1);

            write("{\"revoked\":true}", "owner: revoke");
            assert_eq!(read().expect("signed").len(), 2);
            remove("tidy");
            let refused = read().expect_err("unsigned removal");
            assert!(refused.contains("removed or rewrote"), "{refused}");

            write("{\"revoked\":true}", "restore");
            assert_eq!(read().expect("restored").len(), 2);
            write("{\"revoked\":false}", "rewrite");
            assert!(read().is_err(), "unsigned rewrite");

            write("{\"revoked\":true}", "restore again");
            remove("owner: withdraw");
            assert_eq!(read().expect("signed removal").len(), 1);
        }
    }

    /// A shallow checkout cannot show removals, so it admits nobody.
    #[trace("FR-093-AC-10")]
    #[test]
    fn a_shallow_checkout_has_an_incomplete_history() {
        let (repo, _) = repository(&attestation(), FILE);
        fs::write(repo.path().join(MATERIAL), "after\n").expect("material");
        commit(repo.path(), "second");
        assert!(complete_history(repo.path().to_str().expect("path")));
        let clone = tempfile::tempdir().expect("clone");
        let source = format!("file://{}", repo.path().display());
        let target = clone.path().join("shallow");
        run_git(
            repo.path(),
            &[
                "clone",
                "-q",
                "--depth",
                "1",
                &source,
                target.to_str().expect("path"),
            ],
        );
        assert!(!complete_history(target.to_str().expect("path")));
    }

    fn attestation() -> serde_json::Value {
        json!({
            "protocol": "quoin.inspection-attestation/v1",
            "targets": [{
                "target": {"source": "s", "document": "d", "id": "FR-1-AC-1", "origin": "criterion"},
                "material": [MATERIAL],
                "questions": [{"id": "Q1", "text": "?", "finding": "pass", "note": ""}],
            }],
            "procedure": "read",
            "recording_tool": {"name": "recorder", "version": "1.0"},
            "ci_not_applicable_reason": "requires-human-judgement",
        })
    }

    #[trace("FR-116-AC-2")]
    #[test]
    fn an_attestation_is_admitted_through_its_introducing_commit_while_material_is_unchanged() {
        let (repo, introduced) = repository(&attestation(), FILE);
        let path = repo.path().to_str().expect("path");
        let keys = tempfile::tempdir().expect("tools");
        let signed = verifier(keys.path(), &introduced, "signed_valid");
        let read = |head: &str| {
            inspections(path, Some(&signed), Some(head))
                .expect("attestation")
                .remove(0)
        };
        let admitted = read(&introduced);
        assert_eq!(admitted.signed.commit.as_deref(), Some(introduced.as_str()));
        assert_eq!(
            admitted.signed.signer,
            Signer::Admitted {
                actor: "owner@example.invalid".to_owned(),
                admission_ref: format!("signed-commit:{introduced}"),
            }
        );
        assert_eq!(admitted.material_current, [Some(true)]);

        // Uncommitted material was not what was inspected.
        fs::write(repo.path().join(MATERIAL), "after\n").expect("material");
        assert_eq!(read(&introduced).material_current, [Some(false)]);
        let changed = commit(repo.path(), "change material");
        assert_eq!(read(&changed).material_current, [Some(false)]);

        // A committed record cannot be edited or removed to drop it from a read.
        let mut edited = attestation();
        edited["procedure"] = json!("rewritten");
        fs::write(repo.path().join(FILE), edited.to_string()).expect("edit");
        let refused = inspections(path, Some(&signed), Some(&changed)).expect_err("edited");
        assert!(refused.contains("missing or edited"), "{refused}");
        fs::remove_file(repo.path().join(FILE)).expect("remove");
        let refused = inspections(path, Some(&signed), Some(&changed)).expect_err("removed");
        assert!(refused.contains("missing or edited"), "{refused}");

        // A record nobody committed is read and admits nobody.
        fs::write(repo.path().join(FILE), attestation().to_string()).expect("restore");
        let added = "spec/evidence/inspections/b.json";
        let mut other_protocol = attestation();
        other_protocol["protocol"] = json!("quoin.inspection-attestation/v9");
        fs::write(repo.path().join(added), other_protocol.to_string()).expect("added");
        let all = inspections(path, Some(&signed), Some(&changed)).expect("both");
        assert_eq!(all.len(), 2);
        assert!(matches!(all[1].signed.signer, Signer::Unavailable(_)));
        assert_eq!(
            all[1].signed.record.protocol,
            "quoin.inspection-attestation/v9"
        );
        assert_eq!(all[1].signed.record.targets.len(), 1);
    }

    /// Git without the hardening, to show that a hiding method does hide.
    fn plain(repo: &Path, arguments: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(arguments)
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("UTF-8")
    }

    fn plain_status(repo: &Path) -> String {
        plain(
            repo,
            &[
                "status",
                "--porcelain",
                "--untracked-files=all",
                "--",
                MATERIAL,
                "docs",
            ],
        )
    }

    /// A repository whose material is a file and a directory, with a committed
    /// ignore rule for `*.log`.
    fn material_repository() -> (tempfile::TempDir, String) {
        let (repo, _) = repository(&attestation(), FILE);
        fs::create_dir(repo.path().join("docs")).expect("docs");
        fs::write(repo.path().join("docs/a.md"), "a\n").expect("document");
        fs::write(repo.path().join(".gitignore"), "*.log\n").expect("ignore");
        run_git(repo.path(), &["add", "--", "docs", ".gitignore"]);
        run_git(repo.path(), &["commit", "-q", "-m", "add docs"]);
        let head = run_git(repo.path(), &["rev-parse", "HEAD"]);
        (repo, head)
    }

    fn current(repo: &Path, performed: &str, head: &str) -> Option<bool> {
        let material = [MATERIAL.to_owned(), "docs".to_owned()];
        material_unchanged(repo.to_str().expect("path"), performed, head, &material)
    }

    #[trace("FR-116-AC-22")]
    #[test]
    fn only_a_committed_ignore_rule_hides_an_untracked_file() {
        let (repo, head) = material_repository();
        let root = repo.path();
        let read = || current(root, &head, &head);
        fs::write(root.join("docs/build.log"), "log\n").expect("log");
        assert_eq!(read(), Some(true));

        let hidden = root.join("docs/hidden.md");
        fs::write(&hidden, "unseen\n").expect("hidden");
        assert_eq!(read(), Some(false));

        let exclude = root.join(".git/info/exclude");
        fs::create_dir_all(exclude.parent().expect("info")).expect("info");
        fs::write(&exclude, "hidden.md\n").expect("exclude");
        assert_eq!(plain_status(root), "");
        assert_eq!(read(), Some(false), "info/exclude");
        fs::remove_file(&exclude).expect("remove exclude");

        let elsewhere = tempfile::tempdir().expect("excludes");
        let excludes = elsewhere.path().join("ignore");
        fs::write(&excludes, "hidden.md\n").expect("excludes");
        run_git(
            root,
            &[
                "config",
                "core.excludesFile",
                excludes.to_str().expect("path"),
            ],
        );
        assert_eq!(plain_status(root), "");
        assert_eq!(read(), Some(false), "core.excludesFile");
        run_git(root, &["config", "--unset", "core.excludesFile"]);

        fs::write(root.join("docs/.gitignore"), "hidden.md\n.gitignore\n").expect("rule");
        assert_eq!(plain_status(root), "");
        assert_eq!(read(), Some(false), "uncommitted .gitignore");
        fs::remove_file(root.join("docs/.gitignore")).expect("remove rule");

        fs::write(root.join(".gitignore"), "*.log\nhidden.md\n").expect("edit");
        assert_eq!(plain_status(root), "");
        assert_eq!(read(), Some(false), "edited .gitignore");
    }

    #[trace("FR-116-AC-22")]
    #[test]
    fn an_index_that_hides_a_file_leaves_currency_unevaluated() {
        for (set, clear) in [
            ("--assume-unchanged", "--no-assume-unchanged"),
            ("--skip-worktree", "--no-skip-worktree"),
        ] {
            let (repo, head) = material_repository();
            let root = repo.path();
            run_git(root, &["update-index", set, MATERIAL]);
            fs::write(root.join(MATERIAL), "after\n").expect("material");
            assert_eq!(plain_status(root), "", "{set}");
            assert_eq!(current(root, &head, &head), None, "{set}");
            run_git(root, &["update-index", clear, MATERIAL]);
            assert_eq!(current(root, &head, &head), Some(false), "{set}");
        }
    }

    #[trace("FR-116-AC-22")]
    #[test]
    fn a_filesystem_monitor_does_not_answer_for_the_work_tree() {
        let (repo, head) = material_repository();
        let root = repo.path();
        let tools = tempfile::tempdir().expect("tools");
        let monitor = tools.path().join("monitor");
        quoin_test_support::write_script(&monitor, b"#!/bin/sh\nprintf 'token\\0'\n")
            .expect("monitor");
        run_git(
            root,
            &["config", "core.fsmonitor", monitor.to_str().expect("path")],
        );
        plain(root, &["update-index", "--fsmonitor"]);
        plain_status(root);
        fs::write(root.join(MATERIAL), "after\n").expect("material");
        assert_eq!(plain_status(root), "");
        assert_eq!(current(root, &head, &head), Some(false));
    }

    /// A replacement of `replaced` that is a root commit holding the tree of
    /// HEAD.
    fn replace_with_head_tree(repo: &Path, replaced: &str) {
        let substitute = run_git(repo, &["commit-tree", "HEAD^{tree}", "-m", "substitute"]);
        plain(repo, &["replace", replaced, &substitute]);
    }

    #[trace("FR-116-AC-22")]
    #[test]
    fn a_replacement_ref_hides_no_material_change() {
        let (repo, performed) = material_repository();
        let root = repo.path();
        fs::write(root.join(MATERIAL), "after\n").expect("material");
        let head = commit(root, "change material");
        replace_with_head_tree(root, &performed);
        plain(root, &["diff", "--quiet", &performed, &head]);
        assert_eq!(current(root, &performed, &head), Some(false));
    }

    #[trace("FR-116-AC-22")]
    #[test]
    fn a_converted_line_ending_is_not_what_was_inspected() {
        // Inspection currency keeps the strict byte rule.
        let (repo, head) = material_repository();
        let root = repo.path();
        run_git(root, &["config", "core.autocrlf", "true"]);
        assert_eq!(current(root, &head, &head), Some(true));
        fs::write(root.join("docs/a.md"), "a\r\n").expect("convert");
        assert_eq!(current(root, &head, &head), Some(false));
    }

    #[trace("FR-116-AC-22", "FR-093-AC-10")]
    #[test]
    fn a_record_in_a_checkout_with_converted_line_endings_stays_attributed() {
        let (repo, _) = repository(&attestation(), FILE);
        let root = repo.path();
        let record = serde_json::to_string_pretty(&attestation()).expect("record");
        fs::write(root.join(FILE), record).expect("record");
        run_git(root, &["add", "--", FILE]);
        run_git(root, &["commit", "-q", "--amend", "--no-edit"]);
        let head = run_git(root, &["rev-parse", "HEAD"]);
        run_git(root, &["config", "core.autocrlf", "true"]);
        fs::remove_file(root.join(FILE)).expect("remove");
        run_git(root, &["checkout", "--", FILE]);
        let converted = fs::read_to_string(root.join(FILE)).expect("converted");
        assert!(converted.contains("\r\n"), "the checkout converted nothing");

        let tools = tempfile::tempdir().expect("tools");
        let signed = verifier(tools.path(), &head, "signed_valid");
        let path = root.to_str().expect("path");
        let read = inspections(path, Some(&signed), Some(&head)).expect("converted checkout");
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].signed.commit.as_deref(), Some(head.as_str()));
        assert!(matches!(read[0].signed.signer, Signer::Admitted { .. }));

        let edited = converted.replace("\"protocol\"", "\"edited\": 1,\r\n  \"protocol\"");
        assert_ne!(edited, converted);
        fs::write(root.join(FILE), edited).expect("edit");
        let refused = inspections(path, Some(&signed), Some(&head)).expect_err("edited");
        assert!(refused.contains("missing or edited"), "{refused}");
    }

    #[trace("FR-166-AC-2")]
    #[test]
    fn a_read_without_git_attributes_no_record_to_a_commit() {
        let (repo, _) = repository(&attestation(), FILE);
        let (inspections, waivers) =
            records_on_disk(repo.path().to_str().expect("path")).expect("records");
        assert_eq!(waivers.len(), 0);
        assert_eq!(inspections.len(), 1);
        let only = &inspections[0];
        assert_eq!(only.signed.commit, None);
        assert!(matches!(only.signed.signer, Signer::Unavailable(_)));
        assert_eq!(only.material_current, [None]);
    }

    /// A record of a protocol this build does not read keeps the target it names
    /// when that target states `-0`, so the obligation stays reported.
    #[trace("FR-116-AC-2", "FR-116-AC-17")]
    #[test]
    fn an_unread_record_keeps_a_target_on_row_negative_zero() {
        let target =
            r#"{"source":"s","document":"d","id":"FR-1-AC-1","origin":"o","row":-0,"line":-0}"#;
        let repo = tempfile::tempdir().expect("repository");
        for (file, stored) in [
            (
                FILE,
                format!(r#"{{"protocol":"other/v9","targets":[{{"target":{target}}}]}}"#),
            ),
            (
                "spec/evidence/waivers/w.json",
                format!(r#"{{"protocol":"other/v9","target":{target}}}"#),
            ),
        ] {
            let path = repo.path().join(file);
            fs::create_dir_all(path.parent().expect("directory")).expect("directory");
            fs::write(path, stored).expect("record");
        }
        let (inspections, waivers) =
            records_on_disk(repo.path().to_str().expect("path")).expect("records");
        let inspected = &inspections[0].signed.record.targets;
        assert_eq!(inspected.len(), 1);
        assert_eq!(
            (inspected[0].target.row, inspected[0].target.line),
            (Some(0), Some(0))
        );
        assert_eq!(waivers.len(), 1);
        assert_eq!(waivers[0].record.obligation, "FR-1-AC-1");
    }

    /// Stored Inspection attestations and waivers, written out as the store
    /// holds them, re-serialize from their typed reading byte for byte.
    #[trace("NFR-025-AC-3", "NFR-025-M-2")]
    #[test]
    fn stored_attestations_and_waivers_reserialize_byte_identically() {
        const ATTESTATION: &str = r#"{
  "ci_not_applicable_reason": "requires-human-judgement",
  "procedure": "read the workflow",
  "protocol": "quoin.inspection-attestation/v1",
  "recording_tool": {
    "name": "quoin",
    "version": "0.1.0"
  },
  "targets": [
    {
      "material": [
        "ci.yml"
      ],
      "questions": [
        {
          "finding": "pass",
          "id": "Q1",
          "note": "yes",
          "text": "is it gated"
        }
      ],
      "target": {
        "document": "d",
        "id": "FR-1-AC-1",
        "line": 12,
        "origin": "criterion",
        "row": 1,
        "source": "s"
      }
    }
  ]
}
"#;
        const WAIVER: &str = r#"{
  "approval_ref": "APR-1",
  "obligation": "FR-1-AC-1",
  "protocol": "quoin.waiver/v1",
  "reason": "later",
  "target": {
    "document": "d",
    "id": "FR-1-AC-1",
    "origin": "criterion",
    "source": "s"
  }
}
"#;
        let reserialized = |record: serde_json::Value| {
            let value =
                quoin_store::parse_strict_json_str(&record.to_string()).expect("typed record");
            quoin_store::canonical_json_bytes(&value).expect("canonical bytes")
        };
        let repo = tempfile::tempdir().expect("repository");
        for (file, stored) in [
            (FILE, ATTESTATION),
            ("spec/evidence/waivers/w.json", WAIVER),
        ] {
            let path = repo.path().join(file);
            fs::create_dir_all(path.parent().expect("directory")).expect("directory");
            fs::write(path, stored).expect("record");
        }
        let (inspections, waivers) =
            records_on_disk(repo.path().to_str().expect("path")).expect("records");
        assert_eq!((inspections.len(), waivers.len()), (1, 1));
        assert_eq!(
            reserialized(serde_json::to_value(&inspections[0].signed.record).expect("record")),
            ATTESTATION.as_bytes()
        );
        assert_eq!(
            reserialized(serde_json::to_value(&waivers[0].record).expect("record")),
            WAIVER.as_bytes()
        );
    }

    #[trace("FR-116-AC-22", "FR-093-AC-10")]
    #[test]
    fn a_replacement_ref_does_not_move_a_record_onto_a_signed_commit() {
        let (repo, introduced) = repository(&attestation(), FILE);
        let root = repo.path();
        let tools = tempfile::tempdir().expect("tools");
        let signed = verifier(tools.path(), &introduced, "signed_valid");
        let mut rewritten = attestation();
        rewritten["procedure"] = json!("rewritten");
        fs::write(root.join(FILE), rewritten.to_string()).expect("rewrite");
        let head = commit(root, "rewrite the record");
        replace_with_head_tree(root, &introduced);
        assert_eq!(
            plain(root, &["show", &format!("{introduced}:{FILE}")]),
            rewritten.to_string()
        );
        let path = root.to_str().expect("path");
        // The rewrite removed a signed record's bytes, so the read is refused
        // rather than admitting the new bytes under the old signature.
        let refused = inspections(path, Some(&signed), Some(&head)).expect_err("rewritten");
        assert!(refused.contains("removed or rewrote"), "{refused}");
        assert_eq!(
            introducing_commit(path, &[(FILE.to_owned(), rewritten.to_string().as_bytes())]),
            None
        );
    }

    #[trace("FR-116-AC-22", "FR-093-AC-10")]
    #[test]
    fn a_graft_does_not_move_the_introducing_commit() {
        let (repo, introduced) = repository(&attestation(), FILE);
        let root = repo.path();
        fs::write(root.join(MATERIAL), "after\n").expect("material");
        let head = commit(root, "change material");
        let grafts = root.join(".git/info/grafts");
        fs::create_dir_all(grafts.parent().expect("info")).expect("info");
        fs::write(&grafts, format!("{head}\n")).expect("grafts");
        let bytes = attestation().to_string();
        assert_eq!(
            introducing_commit(
                root.to_str().expect("path"),
                &[(FILE.to_owned(), bytes.as_bytes())]
            )
            .as_deref(),
            Some(introduced.as_str())
        );
        assert_eq!(
            plain(root, &["log", "--diff-filter=A", "--format=%H", "--", FILE]).trim(),
            head
        );
    }

    #[trace("FR-116-AC-22")]
    #[test]
    fn a_clean_filter_does_not_hide_an_edit() {
        let (repo, head) = material_repository();
        let root = repo.path();
        let attributes = root.join(".git/info/attributes");
        fs::create_dir_all(attributes.parent().expect("info")).expect("info");
        fs::write(&attributes, format!("{MATERIAL} filter=hide\n")).expect("attributes");
        plain(root, &["config", "filter.hide.clean", "echo before"]);
        fs::write(root.join(MATERIAL), "hidden\n").expect("material");
        assert_eq!(plain_status(root), "");
        assert_eq!(current(root, &head, &head), Some(false));
    }

    #[trace("FR-116-AC-22")]
    #[test]
    fn a_trusted_stat_cache_does_not_hide_an_edit() {
        let (repo, head) = material_repository();
        let root = repo.path();
        let past = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        let write = |content: &str| {
            fs::write(root.join(MATERIAL), content).expect("material");
            fs::File::options()
                .write(true)
                .open(root.join(MATERIAL))
                .expect("open")
                .set_modified(past)
                .expect("mtime");
        };
        plain(root, &["config", "core.checkStat", "minimal"]);
        plain(root, &["config", "core.trustctime", "false"]);
        write("before\n");
        plain(root, &["update-index", "--really-refresh"]);
        write("edited\n");
        assert_eq!(plain_status(root), "");
        assert_eq!(current(root, &head, &head), Some(false));
    }

    #[trace("FR-116-AC-22")]
    #[test]
    fn an_ignored_mode_change_and_a_staged_edit_are_not_current() {
        use std::os::unix::fs::PermissionsExt as _;

        let (repo, head) = material_repository();
        let root = repo.path();
        let mode = |mode| {
            fs::set_permissions(root.join(MATERIAL), fs::Permissions::from_mode(mode))
                .expect("mode");
        };
        plain(root, &["config", "core.fileMode", "false"]);
        mode(0o755);
        assert_eq!(plain_status(root), "");
        assert_eq!(current(root, &head, &head), Some(false), "core.fileMode");
        mode(0o644);
        assert_eq!(current(root, &head, &head), Some(true));

        fs::write(root.join(MATERIAL), "staged\n").expect("material");
        plain(root, &["add", "--", MATERIAL]);
        fs::write(root.join(MATERIAL), "before\n").expect("material");
        assert_eq!(current(root, &head, &head), Some(false), "staged");
    }

    #[trace("FR-116-AC-22")]
    #[test]
    fn a_moved_work_tree_or_a_subdirectory_is_unevaluated() {
        let (repo, head) = material_repository();
        let root = repo.path();
        let path = root.to_str().expect("path");
        let subdirectory = root.join("docs");
        let material = ["a.md".to_owned()];
        assert_eq!(
            material_unchanged(
                subdirectory.to_str().expect("path"),
                &head,
                &head,
                &material
            ),
            None
        );
        assert!(!complete_history(subdirectory.to_str().expect("path")));

        let elsewhere = tempfile::tempdir().expect("elsewhere");
        fs::create_dir(elsewhere.path().join("docs")).expect("docs");
        for (file, content) in [
            (MATERIAL, "before\n"),
            ("docs/a.md", "a\n"),
            (".gitignore", "*.log\n"),
        ] {
            fs::write(elsewhere.path().join(file), content).expect("copy");
        }
        plain(
            root,
            &[
                "config",
                "core.worktree",
                elsewhere.path().to_str().expect("path"),
            ],
        );
        fs::write(root.join(MATERIAL), "after\n").expect("material");
        assert_eq!(plain_status(root).matches(MATERIAL).count(), 0);
        assert_eq!(current(root, &head, &head), None);
        assert!(!complete_history(path));
        let bytes = attestation().to_string();
        assert_eq!(
            introducing_commit(path, &[(FILE.to_owned(), bytes.as_bytes())]),
            None
        );
    }

    /// A signature program the repository names, with log signatures shown,
    /// would write into the output the introducing commit is read from.
    #[trace("FR-116-AC-22", "FR-093-AC-10")]
    #[test]
    fn a_configured_signature_program_never_runs() {
        let (repo, _) = repository(&json!({"kept": true}), "spec/kept.json");
        let root = repo.path();
        let tools = tempfile::tempdir().expect("tools");
        let program = tools.path().join("gpg");
        let ran = tools.path().join("ran");
        quoin_test_support::write_script(
            &program,
            format!(
                "#!/bin/sh\ncase \"$*\" in\n*--verify*) : > '{}'; echo 'commit 0000000000000000000000000000000000000000' >&2;;\n*) cat >/dev/null; printf '\\n[GNUPG:] SIG_CREATED \\n' >&2; printf -- '-----BEGIN PGP SIGNATURE-----\\n\\nfake\\n-----END PGP SIGNATURE-----\\n';;\nesac\n",
                ran.display()
            )
            .as_bytes(),
        )
        .expect("program");
        plain(
            root,
            &["config", "gpg.program", program.to_str().expect("path")],
        );
        plain(root, &["config", "log.showSignature", "true"]);
        fs::create_dir_all(root.join(FILE).parent().expect("parent")).expect("directory");
        let bytes = attestation().to_string();
        fs::write(root.join(FILE), &bytes).expect("record");
        plain(root, &["add", "--", FILE]);
        plain(root, &["commit", "-q", "-S", "-m", "signed record"]);
        let introduced = run_git(root, &["rev-parse", "HEAD"]);

        let found = introducing_commit(
            root.to_str().expect("path"),
            &[(FILE.to_owned(), bytes.as_bytes())],
        );
        assert_eq!(found.as_deref(), Some(introduced.as_str()));
        assert!(!ran.exists(), "the repository's gpg.program ran");
        plain(root, &["log", "-1"]);
        assert!(ran.exists(), "plain git runs it");
    }

    #[trace("FR-116-AC-17")]
    #[test]
    fn a_waiver_without_an_admitted_signature_admits_nobody() {
        let waiver = json!({
            "protocol": "quoin.waiver/v1",
            "obligation": "FR-1-AC-1",
            "target": {"source": "s", "document": "d", "id": "FR-1-AC-1", "origin": "criterion"},
            "approval_ref": "APR-1",
            "reason": "later",
        });
        let file = "spec/evidence/waivers/w.json";
        let (repo, introduced) = repository(&waiver, file);
        let path = repo.path().to_str().expect("path");
        let tools = tempfile::tempdir().expect("tools");
        let unsigned = verifier(tools.path(), &introduced, "unsigned");
        for configured in [Some(&unsigned), None] {
            let admitted = waivers(path, configured).expect("waiver");
            assert!(matches!(admitted[0].signer, Signer::Unavailable(_)));
        }
    }
}
