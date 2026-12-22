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
use crate::protocol::Diagnostic;

const POLICY: &str = "authorization_policy";
const ROLE: &str = "role";
const PERMISSION: &str = "permission";
const ASSET: &str = "asset";
/// The record type whose contract declares the regulated categories.
pub const CLASSIFICATION: &str = "data_classification";
/// The field of [`CLASSIFICATION`] that lists them.
pub const CATEGORIES: &str = "regulated_categories";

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
        records.check_governed(document, &declaration.cedar_entities)?;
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

/// The assets of the repository, sorted by whether a question can be about them.
#[derive(Default)]
pub(super) struct Assets<'a> {
    /// The assets that carry data of a watched category.
    pub(super) watched: BTreeSet<&'a str>,
    /// What was left out, and why.
    pub(super) notices: Vec<Diagnostic>,
}

/// The records of the repository, by id.
pub(super) struct Records<'a> {
    corpus: &'a Corpus,
    /// The `<org>/<repo>` of the repository, when it is known.
    repository: Option<&'a str>,
    by_id: BTreeMap<&'a str, Vec<&'a Document>>,
}

impl<'a> Records<'a> {
    /// Index the corpus. A file that could not be read as a record could be any
    /// of the records a question depends on, so it stops the run.
    pub(super) fn new(corpus: &'a Corpus, repository: Option<&'a str>) -> Result<Self> {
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
        Ok(Self {
            corpus,
            repository,
            by_id,
        })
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

    /// The id that `target` names in this repository, or why it names none. A
    /// record of another repository can have the same last part.
    #[implements("FR-275-AC-17")]
    fn local_id<'t>(&self, target: &'t str) -> std::result::Result<&'t str, String> {
        let Some(qualified) = target.strip_prefix("ix://") else {
            return Ok(target);
        };
        let Some(repository) = self.repository else {
            return Err(
                "this repository has no git origin remote that names its <org>/<repo>, so no qualified id can be resolved"
                    .to_owned(),
            );
        };
        qualified
            .rsplit_once('/')
            .filter(|(owner, _)| owner.eq_ignore_ascii_case(repository))
            .map(|(_, id)| id)
            .ok_or_else(|| {
                format!(
                    "this repository is {repository}, by its git origin remote, and only ix://{repository}/<id> names a record of it"
                )
            })
    }

    /// The record of any type that `from` names in `field`.
    fn referenced(&self, from: &Document, field: &str, target: &str) -> Result<&'a Document> {
        let refuse = |detail| unresolved(from, field, target, detail);
        self.find(self.local_id(target).map_err(refuse)?)?
            .ok_or_else(|| refuse("no record of this repository has this id".to_owned()))
    }

    /// The valid record of one type that `from` names in `field`.
    fn target(
        &self,
        from: &Document,
        field: &str,
        target: &str,
        kind: &str,
    ) -> Result<&'a Document> {
        let found = self.referenced(from, field, target)?;
        if found.kind == kind {
            valid(found)
        } else {
            let detail = format!("no {kind} record has this id");
            Err(unresolved(from, field, target, detail))
        }
    }

    /// Refuse a role that the policy links to but does not map: no question
    /// would be asked about it. The link type is not read, because a misspelled
    /// `governs` would hide the role.
    #[implements("FR-275-AC-20")]
    fn check_governed(&self, policy: &Document, entities: &CedarEntities) -> Result<()> {
        for (kind, target) in links(policy)? {
            let linked = if kind == "governs" {
                Some(self.referenced(policy, kind, target)?)
            } else {
                self.local_id(target)
                    .ok()
                    .map_or(Ok(None), |id| self.find(id))?
            };
            if let Some(role) = linked
                && role.kind == ROLE
                && !entities.roles.contains_key(&role.id)
            {
                return Err(PolicyQuestionError::new(
                    Refusal::UnmappedGovernedRole,
                    "cedar_entities.roles",
                    &role.id,
                    "the policy governs this role, which has no Cedar name",
                ));
            }
        }
        Ok(())
    }

    /// Refuse a record whose `object` is one of the types read here and whose
    /// `type` is another: a misspelled `type` would leave it out unseen.
    #[implements("FR-275-AC-22")]
    pub(super) fn check_types(&self) -> Result<()> {
        for document in &self.corpus.documents {
            let object = document.frontmatter.get("object").and_then(Value::as_str);
            if let Some(object) = object.filter(|object| CHECKED_TYPES.contains(object))
                && object != document.kind
            {
                return Err(PolicyQuestionError::new(
                    Refusal::MismatchedRecordType,
                    format!("{}.type", document.id),
                    &document.kind,
                    format!(
                        "{}: object is {object}, so type must be {object}",
                        document.path.display()
                    ),
                ));
            }
        }
        Ok(())
    }

    /// Name each role without a Cedar name. The policy links to none of them,
    /// or [`Self::check_governed`] had refused it.
    #[implements("FR-275-AC-23")]
    pub(super) fn unmapped_roles(&self, entities: &CedarEntities) -> Vec<Diagnostic> {
        self.of_kind(ROLE)
            .filter(|role| !entities.roles.contains_key(&role.id))
            .map(|role| {
                notice(
                    "unmapped_role",
                    role,
                    "nothing is asked about it: the policy neither maps nor links to it",
                    ("path", &role.path.display().to_string()),
                )
            })
            .collect()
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
        for (_, target) in links(role)?
            .into_iter()
            .filter(|(kind, _)| *kind == "grants")
        {
            let permission = self.target(role, "grants", target, PERMISSION)?;
            let asset = self.permitted_asset(permission)?;
            grants.insert((asset, verb(permission).unwrap_or_default().to_owned()));
        }
        Ok(grants)
    }

    /// The one asset a permission names, by its `acts_on` link or by its older
    /// `resource` field.
    fn permitted_asset(&self, permission: &Document) -> Result<String> {
        let linked: Vec<&str> = links(permission)?
            .into_iter()
            .filter(|(kind, _)| *kind == "acts_on")
            .map(|(_, target)| target)
            .collect();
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
        let (name, target) = match (linked.as_slice(), field) {
            ([target], None) => ("acts_on", *target),
            ([], Some(Value::String(resource))) => ("resource", resource.as_str()),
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
        Ok(self.target(permission, name, target, ASSET)?.id.clone())
    }

    /// Which assets are watched. Every asset is checked before this is decided,
    /// so that a damaged classification link cannot make one unwatched, and an
    /// asset that is not watched is named in a notice.
    #[implements("FR-275-AC-3", "FR-275-AC-18", "FR-275-AC-20", "FR-275-AC-21")]
    pub(super) fn assets(
        &self,
        entities: &CedarEntities,
        watched: &BTreeSet<String>,
    ) -> Result<Assets<'a>> {
        let mut assets = Assets::default();
        for asset in self.of_kind(ASSET) {
            self.find(&asset.id)?;
            let asset = valid(asset)?;
            let mut classified = false;
            let mut categories: BTreeSet<&str> = BTreeSet::new();
            for (kind, target) in links(asset)? {
                if kind == "references" {
                    let found = self.referenced(asset, kind, target)?;
                    if found.kind == CLASSIFICATION {
                        classified = true;
                        categories.extend(regulated(valid(found)?));
                    }
                } else if let Some(notice) = self.other_asset_link(asset, kind, target)? {
                    assets.notices.push(notice);
                }
            }
            if !classified && entities.resources.contains_key(&asset.id) {
                return Err(PolicyQuestionError::new(
                    Refusal::UnclassifiedMappedAsset,
                    "cedar_entities.resources",
                    &asset.id,
                    "the asset references no data classification, so it is not known whether to ask about it",
                ));
            }
            if categories
                .iter()
                .any(|category| watched.contains(*category))
            {
                assets.watched.insert(asset.id.as_str());
            } else if classified {
                let has = if categories.is_empty() {
                    "none".to_owned()
                } else {
                    categories.into_iter().collect::<Vec<_>>().join(", ")
                };
                assets.notices.push(notice(
                    "unwatched_asset",
                    asset,
                    "nothing is asked about it: no classification of it has a watched category",
                    ("categories", &has),
                ));
            } else {
                assets.notices.push(notice(
                    "unclassified_asset",
                    asset,
                    "nothing is asked about it: it references no data classification",
                    ("path", &asset.path.display().to_string()),
                ));
            }
        }
        Ok(assets)
    }

    /// An asset names a classification only by `references`. A link of another
    /// type is refused when it does, and named when its target cannot be read.
    fn other_asset_link(
        &self,
        asset: &Document,
        kind: &str,
        target: &str,
    ) -> Result<Option<Diagnostic>> {
        let (found, reason) = match self.local_id(target) {
            Ok(id) => (
                self.find(id)?,
                "no record of this repository has this id".to_owned(),
            ),
            Err(reason) => (None, reason),
        };
        match found {
            Some(found) if found.kind == CLASSIFICATION => Err(PolicyQuestionError::new(
                Refusal::InvalidRecord,
                "id",
                &asset.id,
                format!(
                    "its {kind} link names the data classification {}; only references does",
                    found.id
                ),
            )),
            Some(_) => Ok(None),
            None => Ok(Some(notice(
                "unresolved_asset_link",
                asset,
                &format!("the target of its {kind} link does not resolve: {reason}"),
                ("target", target),
            ))),
        }
    }

    /// Refuse a permission on a watched asset whose verb has no Cedar action: no
    /// question would be asked about that verb.
    #[implements("FR-275-AC-20")]
    pub(super) fn check_verbs(
        &self,
        entities: &CedarEntities,
        watched: &BTreeSet<&str>,
    ) -> Result<()> {
        for permission in self.of_kind(PERMISSION) {
            let permission = valid(permission)?;
            let asset = self.permitted_asset(permission)?;
            let verb = verb(permission).unwrap_or_default();
            if watched.contains(asset.as_str()) && !entities.actions.contains_key(verb) {
                return Err(PolicyQuestionError::new(
                    Refusal::UnmappedPermissionVerb,
                    "cedar_entities.actions",
                    verb,
                    format!("{} acts on the watched asset {asset}", permission.id),
                ));
            }
        }
        Ok(())
    }

    fn of_kind(&self, kind: &'static str) -> impl Iterator<Item = &'a Document> {
        let corpus = self.corpus;
        corpus
            .documents
            .iter()
            .filter(move |document| document.kind == kind)
    }
}

fn unresolved(from: &Document, field: &str, target: &str, detail: String) -> PolicyQuestionError {
    PolicyQuestionError::new(
        Refusal::UnresolvedReference,
        format!("{}.{field}", from.id),
        target,
        detail,
    )
}

/// A diagnostic about one record, which its context names under its type.
fn notice(code: &str, record: &Document, detail: &str, (name, value): (&str, &str)) -> Diagnostic {
    Diagnostic {
        code: code.to_owned(),
        message: format!("{}: {detail}", record.id),
        context: BTreeMap::from([
            (record.kind.clone(), record.id.clone()),
            (name.to_owned(), value.to_owned()),
        ]),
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

/// The type and target of each authored link, exactly as written. The edges of
/// a [`Document`] name only the last part of a target and leave out an entry
/// that has none.
#[implements("FR-275-AC-18")]
fn links(document: &Document) -> Result<BTreeSet<(&str, &str)>> {
    let refuse =
        |detail: &str| PolicyQuestionError::new(Refusal::InvalidRecord, "id", &document.id, detail);
    let entries = match document.frontmatter.get("relationships") {
        None | Some(Value::Null) => return Ok(BTreeSet::new()),
        Some(Value::Array(entries)) => entries,
        Some(_) => return Err(refuse("relationships is not a list")),
    };
    entries
        .iter()
        .map(|entry| {
            let target = entry
                .get("target")
                .and_then(Value::as_str)
                .ok_or_else(|| refuse("a relationship has no text target"))?;
            let kind = match entry.get("type") {
                None => "references",
                Some(kind) => kind
                    .as_str()
                    .ok_or_else(|| refuse("a relationship has a type that is not text"))?,
            };
            Ok((kind, target))
        })
        .collect()
}

fn verb(permission: &Document) -> Option<&str> {
    permission.frontmatter.get("verb").and_then(Value::as_str)
}

fn regulated(classification: &Document) -> impl Iterator<Item = &str> {
    classification
        .frontmatter
        .get(CATEGORIES)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}
