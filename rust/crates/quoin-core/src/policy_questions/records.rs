// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The authored records a question set is decided from.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use engineering_assurance::policy_analysis::{ChangeImpactBinding, RequestEnvironment};
use ix_trace_rs::implements;
use quoin_quire::records::{Contract, Corpus, Document};
use serde::Deserialize;
use serde_json::Value;

use super::error::{PolicyQuestionError, PolicyQuestionRefusal as Refusal};

const POLICY: &str = "authorization_policy";
const ROLE: &str = "role";
const PERMISSION: &str = "permission";
const ASSET: &str = "asset";
const CLASSIFICATION: &str = "data_classification";

/// The record types whose declared contract a reader must check.
pub const CHECKED_TYPES: &[&str] = &[POLICY, ROLE, PERMISSION, ASSET, CLASSIFICATION];

type Result<T> = std::result::Result<T, PolicyQuestionError>;

/// The fields of the policy record that this generator reads. The record's
/// module owns their contract, which is checked before this is read.
#[derive(Debug, Deserialize)]
pub(super) struct Declaration {
    pub(super) policy_file: String,
    pub(super) schema_file: String,
    pub(super) cedar_entities: CedarEntities,
    #[serde(default)]
    question_trace_bindings: Vec<TraceBinding>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CedarEntities {
    pub(super) principal_type: String,
    pub(super) roles: BTreeMap<String, String>,
    pub(super) resources: BTreeMap<String, String>,
    pub(super) actions: BTreeMap<String, String>,
}

/// One authored trace binding, in either of its two key forms.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum TraceBinding {
    Question {
        role_id: String,
        asset_id: String,
        verb: String,
        trace_ids: BTreeSet<String>,
    },
    Environment(ChangeImpactBinding),
}

/// A role, asset and verb.
pub(super) type QuestionKey = (String, String, String);

/// The authored trace ids, by exact key.
#[derive(Debug, Default)]
pub(super) struct Traces {
    pub(super) questions: BTreeMap<QuestionKey, Vec<String>>,
    pub(super) environments: BTreeMap<RequestEnvironment, Vec<String>>,
}

impl Declaration {
    /// Read the policy record at `path`.
    #[implements("FR-275-AC-4", "FR-275-AC-16")]
    pub(super) fn read(records: &Records<'_>, path: &Path, given: &str) -> Result<Self> {
        let document = records
            .corpus
            .documents
            .iter()
            .find(|document| document.path == path)
            .ok_or_else(|| {
                PolicyQuestionError::new(
                    Refusal::PolicyRecordNotFound,
                    "--policy-record",
                    given,
                    "no record with an id and a type is there",
                )
            })?;
        for field in ["type", "object"] {
            let value = document.frontmatter.get(field);
            if value.and_then(Value::as_str) != Some(POLICY) {
                return Err(PolicyQuestionError::new(
                    Refusal::NotAnAuthorizationPolicy,
                    field,
                    value.map_or_else(
                        || "absent".to_owned(),
                        |value| {
                            value
                                .as_str()
                                .map_or_else(|| value.to_string(), str::to_owned)
                        },
                    ),
                    format!("a policy record needs {field}: {POLICY}"),
                ));
            }
        }
        let document = valid(document)?;
        let declaration =
            Self::deserialize(Value::Object(document.frontmatter.clone())).map_err(|error| {
                PolicyQuestionError::new(
                    Refusal::InvalidRecord,
                    "cedar_entities",
                    &document.id,
                    error.to_string(),
                )
            })?;
        declaration.cedar_entities.check()?;
        Ok(declaration)
    }

    /// The authored trace ids; a key may occur once.
    #[implements("FR-275-AC-12", "FR-275-AC-14", "FR-275-AC-15")]
    pub(super) fn traces(&self) -> Result<Traces> {
        let mut traces = Traces::default();
        for binding in &self.question_trace_bindings {
            let duplicate = match binding {
                TraceBinding::Question {
                    role_id,
                    asset_id,
                    verb,
                    trace_ids,
                } => traces
                    .questions
                    .insert(
                        (role_id.clone(), asset_id.clone(), verb.clone()),
                        trace_ids.iter().cloned().collect(),
                    )
                    .map(|_| format!("role {role_id}, asset {asset_id}, verb {verb}")),
                TraceBinding::Environment(ChangeImpactBinding {
                    request_env,
                    trace_ids,
                }) => {
                    let sorted: BTreeSet<String> = trace_ids.iter().cloned().collect();
                    traces
                        .environments
                        .insert(request_env.clone(), sorted.into_iter().collect())
                        .map(|_| request_env.to_string())
                }
            };
            if let Some(key) = duplicate {
                return Err(PolicyQuestionError::new(
                    Refusal::DuplicateQuestionTraceBinding,
                    "question_trace_bindings",
                    key,
                    "two bindings have this key",
                ));
            }
        }
        Ok(traces)
    }
}

impl CedarEntities {
    /// Each Cedar name must stand for one authored key, and a role's name must
    /// fit on the one line of its generated policy.
    #[implements("FR-275-AC-9", "FR-275-AC-14")]
    fn check(&self) -> Result<()> {
        for (field, refusal, names) in [
            ("roles", Refusal::DuplicateRoleEntityUid, &self.roles),
            ("actions", Refusal::DuplicateActionEntityUid, &self.actions),
            ("resources", Refusal::DuplicateResourceType, &self.resources),
        ] {
            let mut owners: BTreeMap<&str, &str> = BTreeMap::new();
            for (key, name) in names {
                if let Some(owner) = owners.insert(name, key) {
                    return Err(PolicyQuestionError::new(
                        refusal,
                        format!("cedar_entities.{field}"),
                        name,
                        format!("both {owner} and {key} have this Cedar name"),
                    ));
                }
                if name.contains(char::is_control) {
                    return Err(PolicyQuestionError::new(
                        Refusal::InvalidRecord,
                        format!("cedar_entities.{field}.{key}"),
                        name,
                        "a Cedar name holds no control character",
                    ));
                }
            }
        }
        Ok(())
    }
}

/// The records of the repository, by id.
pub(super) struct Records<'a> {
    corpus: &'a Corpus,
    by_id: BTreeMap<&'a str, Vec<&'a Document>>,
}

impl<'a> Records<'a> {
    /// Index the corpus. A file that could not be read as a record could be any
    /// of the records a question depends on, so it stops the run.
    pub(super) fn new(corpus: &'a Corpus) -> Result<Self> {
        let unreadable = corpus
            .unreadable
            .iter()
            .map(|file| (&file.path, file.reason.as_str()))
            .chain(
                corpus
                    .malformed
                    .iter()
                    .map(|path| (path, "its frontmatter is not a record")),
            )
            .next();
        if let Some((path, reason)) = unreadable {
            return Err(PolicyQuestionError::new(
                Refusal::UnreadableRecord,
                "path",
                path.display().to_string(),
                reason,
            ));
        }
        let mut by_id: BTreeMap<&str, Vec<&Document>> = BTreeMap::new();
        for document in &corpus.documents {
            by_id.entry(&document.id).or_default().push(document);
        }
        Ok(Self { corpus, by_id })
    }

    /// The record with this id, whatever its type.
    fn find(&self, id: &str) -> Result<Option<&'a Document>> {
        match self.by_id.get(id).map(Vec::as_slice) {
            None | Some([]) => Ok(None),
            Some([document]) => Ok(Some(document)),
            Some([_, second, ..]) => Err(PolicyQuestionError::new(
                Refusal::DuplicateRecordId,
                "id",
                id,
                format!("{} repeats it", second.path.display()),
            )),
        }
    }

    /// The valid record of one type with this id.
    fn of_type(&self, id: &str, kind: &str) -> Result<Option<&'a Document>> {
        self.find(id)?
            .filter(|document| document.kind == kind)
            .map(valid)
            .transpose()
    }

    /// The record that `from` names in `field`.
    fn target(&self, from: &Document, field: &str, id: &str, kind: &str) -> Result<&'a Document> {
        self.of_type(id, kind)?.ok_or_else(|| {
            PolicyQuestionError::new(
                Refusal::UnresolvedReference,
                format!("{}.{field}", from.id),
                id,
                format!("no {kind} record has this id"),
            )
        })
    }

    /// Refuse a mapping key that names no record.
    #[implements("FR-275-AC-4")]
    pub(super) fn check_mapped(&self, entities: &CedarEntities) -> Result<()> {
        let unknown = |refusal, field: &str, key: &str, detail: &str| {
            PolicyQuestionError::new(refusal, format!("cedar_entities.{field}"), key, detail)
        };
        for id in entities.roles.keys() {
            if self.of_type(id, ROLE)?.is_none() {
                return Err(unknown(
                    Refusal::UnknownMappedRole,
                    "roles",
                    id,
                    "no role record has this id",
                ));
            }
        }
        for id in entities.resources.keys() {
            if self.of_type(id, ASSET)?.is_none() {
                return Err(unknown(
                    Refusal::UnknownMappedAsset,
                    "resources",
                    id,
                    "no asset record has this id",
                ));
            }
        }
        for name in entities.actions.keys() {
            if !self
                .corpus
                .documents
                .iter()
                .any(|document| document.kind == PERMISSION && verb(document) == Some(name))
            {
                return Err(unknown(
                    Refusal::UnknownMappedVerb,
                    "actions",
                    name,
                    "no permission record has this verb",
                ));
            }
        }
        Ok(())
    }

    /// The asset and verb of every permission a role grants directly. A
    /// `references` link to another role is not a grant and is not read.
    #[implements("FR-275-AC-5", "FR-275-AC-9", "FR-275-AC-14")]
    pub(super) fn direct_grants(&self, role_id: &str) -> Result<BTreeSet<(String, String)>> {
        let mut grants = BTreeSet::new();
        let Some(role) = self.of_type(role_id, ROLE)? else {
            return Ok(grants);
        };
        for id in targets(role, "grants") {
            let permission = self.target(role, "grants", id, PERMISSION)?;
            let asset = self.permitted_asset(permission)?;
            grants.insert((asset, verb(permission).unwrap_or_default().to_owned()));
        }
        Ok(grants)
    }

    /// The one asset a permission names, by its `acts_on` link or by its older
    /// `resource` field.
    fn permitted_asset(&self, permission: &Document) -> Result<String> {
        let linked: Vec<&str> = targets(permission, "acts_on").collect();
        let field = permission
            .frontmatter
            .get("resource")
            .filter(|value| !value.is_null());
        let refuse = |refusal, value: String, detail: &str| {
            Err(PolicyQuestionError::new(
                refusal,
                format!("{}.resource", permission.id),
                value,
                detail,
            ))
        };
        let (name, id) = match (linked.as_slice(), field) {
            ([id], None) => ("acts_on", *id),
            ([], Some(Value::String(resource))) => (
                "resource",
                resource.rsplit('/').next().unwrap_or(resource.as_str()),
            ),
            ([], _) => {
                return refuse(
                    Refusal::PermissionWithoutResource,
                    "absent".to_owned(),
                    "the permission names no asset",
                );
            }
            (_, field) => {
                let given = linked
                    .iter()
                    .copied()
                    .chain(field.and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join(", ");
                return refuse(
                    Refusal::AmbiguousPermissionResource,
                    given,
                    "a permission names its asset once, by acts_on or by resource",
                );
            }
        };
        Ok(self.target(permission, name, id, ASSET)?.id.clone())
    }

    /// Every asset that carries data of a watched category.
    #[implements("FR-275-AC-3")]
    pub(super) fn watched_assets(&self, watched: &BTreeSet<String>) -> Result<BTreeSet<&'a str>> {
        let mut assets = BTreeSet::new();
        for asset in &self.corpus.documents {
            if asset.kind != ASSET {
                continue;
            }
            for id in targets(asset, "references") {
                let target = self.find(id)?.ok_or_else(|| {
                    PolicyQuestionError::new(
                        Refusal::UnresolvedReference,
                        format!("{}.references", asset.id),
                        id,
                        "no record has this id, so it could be a watched classification",
                    )
                })?;
                if target.kind == CLASSIFICATION && is_watched(valid(target)?, watched) {
                    assets.insert(valid(asset)?.id.as_str());
                }
            }
        }
        Ok(assets)
    }
}

/// The record itself when it satisfies its declared contract.
fn valid(document: &Document) -> Result<&Document> {
    match &document.contract {
        Contract::Violated(reason) => Err(PolicyQuestionError::new(
            Refusal::InvalidRecord,
            "id",
            &document.id,
            format!("{}: {reason}", document.path.display()),
        )),
        Contract::Satisfied | Contract::NotChecked => Ok(document),
    }
}

fn targets<'d>(document: &'d Document, edge: &'d str) -> impl Iterator<Item = &'d str> {
    document
        .edges
        .iter()
        .filter(move |(_, kind)| kind == edge)
        .map(|(target, _)| target.as_str())
}

fn verb(permission: &Document) -> Option<&str> {
    permission.frontmatter.get("verb").and_then(Value::as_str)
}

fn is_watched(classification: &Document, watched: &BTreeSet<String>) -> bool {
    classification
        .frontmatter
        .get("regulated_categories")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|category| watched.contains(category))
}
