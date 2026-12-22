// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Why no question set was generated.

use crate::error::{CoreError, CoreErrorCode};

/// The stable code of one refusal. A spelling is never renamed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PolicyQuestionRefusal {
    /// A path is not a normalized relative path, or leaves the repository.
    InvalidPath,
    /// A named file does not exist or cannot be read.
    InputUnavailable,
    /// A named path is not a regular file.
    InputNotRegular,
    /// The output directory holds something.
    OutputDirectoryNotEmpty,
    /// The output could not be written.
    OutputFailed,
    /// The records or their module contracts could not be loaded.
    RecordsUnavailable,
    /// A file below the document root could not be read as a record.
    UnreadableRecord,
    /// A watched category is not one that the module declares.
    UnknownWatchedCategory,
    /// The named policy file is not a record below the document root.
    PolicyRecordNotFound,
    /// The record's `type` or `object` is not `authorization_policy`.
    NotAnAuthorizationPolicy,
    /// A record that decides a question breaks its own type's contract.
    InvalidRecord,
    /// A record has the `object` of a type this reads and another `type`.
    MismatchedRecordType,
    /// Two records that decide a question share one id.
    DuplicateRecordId,
    /// A mapping names a role that has no record.
    UnknownMappedRole,
    /// A mapping names an asset that has no record.
    UnknownMappedAsset,
    /// A mapping names a verb that no permission has.
    UnknownMappedVerb,
    /// Two roles have one Cedar `EntityUID`.
    DuplicateRoleEntityUid,
    /// Two verbs have one Cedar `EntityUID`.
    DuplicateActionEntityUid,
    /// Two assets have one Cedar resource type.
    DuplicateResourceType,
    /// Two trace bindings have one key.
    DuplicateQuestionTraceBinding,
    /// A record names a target that the repository does not hold.
    UnresolvedReference,
    /// A permission names no asset.
    PermissionWithoutResource,
    /// A permission names its asset in more than one way.
    AmbiguousPermissionResource,
    /// A watched asset has no Cedar resource type.
    UnmappedWatchedAsset,
    /// A mapped asset has no data classification.
    UnclassifiedMappedAsset,
    /// A permission on a watched asset has a verb without a Cedar action.
    UnmappedPermissionVerb,
    /// The policy governs a role without a Cedar name.
    UnmappedGovernedRole,
    /// The selection needs more questions than one set admits.
    QuestionBudgetExceeded,
    /// The finished set does not satisfy the shared protocol.
    InvalidQuestionSet,
}

impl PolicyQuestionRefusal {
    /// The contractual spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidPath => "invalid_path",
            Self::InputUnavailable => "input_unavailable",
            Self::InputNotRegular => "input_not_regular",
            Self::OutputDirectoryNotEmpty => "output_directory_not_empty",
            Self::OutputFailed => "output_failed",
            Self::RecordsUnavailable => "records_unavailable",
            Self::UnreadableRecord => "unreadable_record",
            Self::UnknownWatchedCategory => "unknown_watched_category",
            Self::PolicyRecordNotFound => "policy_record_not_found",
            Self::NotAnAuthorizationPolicy => "not_an_authorization_policy",
            Self::InvalidRecord => "invalid_record",
            Self::MismatchedRecordType => "mismatched_record_type",
            Self::DuplicateRecordId => "duplicate_record_id",
            Self::UnknownMappedRole => "unknown_mapped_role",
            Self::UnknownMappedAsset => "unknown_mapped_asset",
            Self::UnknownMappedVerb => "unknown_mapped_verb",
            Self::DuplicateRoleEntityUid => "duplicate_role_entity_uid",
            Self::DuplicateActionEntityUid => "duplicate_action_entity_uid",
            Self::DuplicateResourceType => "duplicate_resource_type",
            Self::DuplicateQuestionTraceBinding => "duplicate_question_trace_binding",
            Self::UnresolvedReference => "unresolved_reference",
            Self::PermissionWithoutResource => "permission_without_resource",
            Self::AmbiguousPermissionResource => "ambiguous_permission_resource",
            Self::UnmappedWatchedAsset => "unmapped_watched_asset",
            Self::UnclassifiedMappedAsset => "unclassified_mapped_asset",
            Self::UnmappedPermissionVerb => "unmapped_permission_verb",
            Self::UnmappedGovernedRole => "unmapped_governed_role",
            Self::QuestionBudgetExceeded => "question_budget_exceeded",
            Self::InvalidQuestionSet => "invalid_question_set",
        }
    }

    const fn core_code(self) -> CoreErrorCode {
        match self {
            Self::OutputDirectoryNotEmpty | Self::QuestionBudgetExceeded => CoreErrorCode::Refused,
            Self::OutputFailed | Self::RecordsUnavailable => CoreErrorCode::Io,
            _ => CoreErrorCode::BadRequest,
        }
    }
}

/// One refusal: its code and the field and value at fault.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}: {field} {value:?}: {detail}", .refusal.as_str())]
pub struct PolicyQuestionError {
    /// The stable code.
    pub refusal: PolicyQuestionRefusal,
    /// The authored field or command option at fault.
    pub field: String,
    /// Its value.
    pub value: String,
    /// What is wrong with it.
    pub detail: String,
}

impl PolicyQuestionError {
    /// A refusal of one field.
    #[must_use]
    pub fn new(
        refusal: PolicyQuestionRefusal,
        field: impl Into<String>,
        value: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            refusal,
            field: field.into(),
            value: value.into(),
            detail: detail.into(),
        }
    }
}

impl From<PolicyQuestionError> for CoreError {
    fn from(error: PolicyQuestionError) -> Self {
        Self::new(error.refusal.core_code(), error.to_string())
            .with_context("refusal", error.refusal.as_str())
            .with_context("field", error.field)
            .with_context("value", error.value)
    }
}
