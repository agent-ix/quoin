// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent IX

use super::*;

use std::{
    collections::BTreeSet,
    env,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::{
    ops::{assurance_depth::model::Actor as PlanActor, design_approval::model::BOARD},
    runtime::assurance_depth::Sources,
};
use ix_factory_contracts::{
    identity::{QualifiedRef, SubjectRevision},
    permission::{PermissionScope, SourcePermissionKey, SourcePermissionRegistration},
};
use ix_runtime::identity::{
    Action, Authority, ConnectionId, Enrollment, GrantId, Permission, PersonId, PrincipalId,
    RecoveryEnrollment, RecoveryRole, RoleId, Setup, TenantId,
    postgres::PostgresStore,
    provider::{
        Binding, Connection, ConnectionRef, CredentialKind, EnrollmentVerifier, StatusObservation,
        Subject, VerifiedAssertion, VerifiedEnrollment, Verifier,
    },
    source_permission_owner::{SourcePermissionOwner, SourcePermissionOwnerBinding},
};
use ix_trace_rs::trace;
use std::num::NonZeroU64;
use uuid::Uuid;

struct PostgresEndpoint {
    url: String,
}

impl PostgresEndpoint {
    fn from_environment() -> Self {
        let url = env::var("IX_RUNTIME_TEST_POSTGRES_URL")
            .expect("IX_RUNTIME_TEST_POSTGRES_URL must name a disposable PostgreSQL database");
        Self { url }
    }
}

struct LabVerifier {
    tenant: TenantId,
    connection: ConnectionRef,
    issuer: String,
    audience: String,
    subject: String,
    token: Vec<u8>,
}

impl Verifier for LabVerifier {
    fn verify(
        &self,
        credential: &[u8],
        expected: &Binding,
    ) -> Result<VerifiedAssertion, ix_runtime::identity::Error> {
        if credential != self.token || expected != &Binding::Human {
            return Err(ix_runtime::identity::Error::Denied);
        }
        Ok(VerifiedAssertion {
            tenant: self.tenant,
            connection: self.connection,
            issuer: self.issuer.clone(),
            audience: self.audience.clone(),
            subject: self.subject.clone(),
            authenticated_at: unix_now(),
            expires_at: unix_now() + 3600,
            binding: expected.clone(),
        })
    }
}

impl EnrollmentVerifier for LabVerifier {
    fn verify_enrollment(
        &self,
        evidence: &[u8],
    ) -> Result<VerifiedEnrollment, ix_runtime::identity::Error> {
        if evidence != self.token {
            return Err(ix_runtime::identity::Error::Denied);
        }
        Ok(VerifiedEnrollment {
            tenant: self.tenant,
            connection: self.connection,
            enrollment: Enrollment {
                principal: PrincipalId(NonZeroU64::new(1).unwrap()),
                subject: Subject {
                    connection: self.connection.id,
                    subject: self.subject.clone(),
                    kind: CredentialKind::Human,
                },
                directory_subject: "lab-admin".into(),
                person: PersonId(NonZeroU64::new(1).unwrap()),
            },
            expires_at: unix_now() + 3600,
        })
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock after epoch")
        .as_secs()
}

fn runtime_actor(
    endpoint: &PostgresEndpoint,
) -> (Authority<PostgresStore>, ix_runtime::identity::Actor) {
    let tenant = TenantId(NonZeroU64::new(1).unwrap());
    let now = unix_now();
    let connection = Connection {
        id: ConnectionId(NonZeroU64::new(1).unwrap()),
        revision: NonZeroU64::new(1).unwrap(),
        issuer: "quoin-i54-lab-issuer".into(),
        audience: "quoin-i54-lab-audience".into(),
        kind: CredentialKind::Human,
    };
    let verifier = LabVerifier {
        tenant,
        connection: connection.reference(),
        issuer: connection.issuer.clone(),
        audience: connection.audience.clone(),
        subject: "quoin-i54-admin".into(),
        token: Uuid::new_v4().simple().to_string().into_bytes(),
    };
    let enrollment = verifier
        .verify_enrollment(&verifier.token)
        .expect("generated lab enrollment");
    let proof = connection
        .verify_enrollment(
            tenant,
            &enrollment.enrollment,
            &verifier.token,
            now,
            &verifier,
        )
        .expect("verify generated lab enrollment");
    let recovery = |id: u64, person: u64, role| RecoveryEnrollment {
        person: PersonId(NonZeroU64::new(person).unwrap()),
        subject: Subject {
            connection: ConnectionId(NonZeroU64::new(id).unwrap()),
            subject: format!("quoin-i54-recovery-{id}"),
            kind: CredentialKind::Recovery,
        },
        role,
    };
    let connections = vec![
        connection.clone(),
        Connection {
            id: ConnectionId(NonZeroU64::new(2).unwrap()),
            revision: NonZeroU64::new(1).unwrap(),
            issuer: "quoin-i54-recovery-customer".into(),
            audience: "quoin-i54-recovery-customer".into(),
            kind: CredentialKind::Recovery,
        },
        Connection {
            id: ConnectionId(NonZeroU64::new(3).unwrap()),
            revision: NonZeroU64::new(1).unwrap(),
            issuer: "quoin-i54-recovery-independent".into(),
            audience: "quoin-i54-recovery-independent".into(),
            kind: CredentialKind::Recovery,
        },
    ];
    let store =
        ix_runtime::identity::test_support::postgres_store_transactions_fixture(&endpoint.url)
            .expect("connect Runtime owner to trusted PostgreSQL endpoint");
    let authority = Authority::new(store);
    authority
        .provision(
            Setup {
                tenant,
                connections,
                administrator: proof,
                ceiling: BTreeSet::from([
                    Permission::tenant(Action::Read),
                    Permission::tenant(Action::Submit),
                    Permission::tenant(Action::Administer),
                ]),
                administrator_role: RoleId(NonZeroU64::new(1).unwrap()),
                administrator_grant: GrantId(NonZeroU64::new(1).unwrap()),
                expires_at: now + 3600,
                depth: 2,
                recovery: [
                    recovery(2, 2, RecoveryRole::Customer),
                    recovery(3, 3, RecoveryRole::Independent),
                ],
            },
            now,
        )
        .expect("provision Runtime lab authority");
    let lifecycle = connection
        .observe_status(
            tenant,
            StatusObservation {
                tenant,
                connection: connection.reference(),
                issuer: connection.issuer.clone(),
                subject: enrollment.enrollment.directory_subject.clone(),
                revision: 1,
                active: true,
                observed_at: now,
                fresh_through: now + 3600,
            },
            now,
        )
        .expect("observe generated active lab enrollment");
    authority
        .observe(lifecycle, now)
        .expect("record Runtime lab enrollment status");
    let credential = connection
        .authenticate(tenant, &Binding::Human, &verifier.token, now, &verifier)
        .expect("authenticate generated lab credential");
    let actor = authority
        .sign_in(&credential, now)
        .expect("sign in generated lab credential");
    (authority, actor)
}

fn source_owner(
    domain: &ix_factory_contracts::permission::SourcePermissionDomain,
) -> SourcePermissionOwner {
    let qualified = |id: &str| QualifiedRef {
        kind: "lab".into(),
        issuer: "quoin-i54".into(),
        issued_id: id.into(),
    };
    let revision = |id: &str| SubjectRevision {
        subject: qualified(id),
        revision: "1".into(),
    };
    let key = SourcePermissionKey {
        participant: domain.participant.clone(),
        participant_epoch: domain.participant_epoch.clone(),
        source: domain.source.clone(),
        guard: revision("guard"),
        scope: PermissionScope {
            native_authority: domain.native_authority.clone(),
            tenant: domain.tenant.clone(),
            case: revision("case"),
            assignment: revision("assignment"),
            assignment_epoch: "1".into(),
            native_generation: qualified("generation"),
            first_e160: qualified("first-e160"),
            intent: qualified("intent"),
            admission: qualified("admission"),
            transition: revision("transition"),
        },
    };
    let registration = SourcePermissionRegistration {
        operation: qualified("enrollment"),
        key,
        authority: domain.source_authority.clone(),
        adapter: revision("adapter"),
        endpoint: revision("endpoint"),
        decoder: revision("decoder"),
        adoption: domain.scope.clone(),
    };
    SourcePermissionOwner::new(
        vec![SourcePermissionOwnerBinding {
            registration,
            domain: domain.clone(),
        }],
        GrantId(NonZeroU64::new(1).unwrap()),
        GrantId(NonZeroU64::new(1).unwrap()),
    )
    .expect("trusted Runtime source owner mapping")
}

#[test]
#[ignore = "requires IX_RUNTIME_TEST_POSTGRES_URL naming a disposable PostgreSQL database"]
#[trace("FR-312-AC-6")]
fn m70_writer_submits_with_confirmed_runtime_original() {
    let postgres = PostgresEndpoint::from_environment();
    let (authority, actor) = runtime_actor(&postgres);
    let mut cut = crate::runtime::assurance_depth::tests::candidate();
    cut.policy.as_mut().unwrap().duration = Some((60, cut.clock.clone()));
    let lab = crate::runtime::assurance_depth::tests::agreed(&mut cut);
    let writer = lab.writer();
    let admission = crate::runtime::assurance_depth::tests::locator(&cut, 3);
    let duty = lab.handoffs(&writer, &cut).remove(0);
    lab.authorize(duty.clone());
    writer
        .compare_duty(&admission, &duty.request, &mut |_| Ok(()))
        .expect("qualify original duty before M70 mutation");

    crate::ops::assurance_depth::tests::local(&mut cut, "E196", 26, PlanActor::ReviewReader);
    cut.original.issuer = BOARD.into();
    let winner = cut.original.clone();
    cut.bytes = vec![26, 0, 255];
    cut.observation = Some(crate::ops::assurance_depth::model::Observation::Retirement(
        winner,
        crate::ops::assurance_depth::tests::c("reason"),
    ));
    let prior = crate::runtime::assurance_depth::PriorPlan {
        key: cut.plan.clone(),
        version: 3,
    };
    lab.prior(cut.plan.clone(), 3);
    let domain = lab
        .domain(&cut.scope.subject, Some(&prior))
        .expect("Runtime-enrolled M70 prior-plan domain");
    let owner = source_owner(&domain);
    let refresh = || Ok(actor.clone());
    let caller = RuntimePermissionCaller::new(&owner, &authority, &actor, &refresh);
    let flow_home = tempfile::tempdir().expect("temporary Flow Runner root");
    let flow = ix_flow::runner::Runner::new(flow_home.path().to_owned(), std::path::Path::new("."));
    let writer = lab.writer();
    let enrollment = crate::runtime::production::AssessmentEnrollment {
        uid: writer.uid,
        store: writer.store,
        model: writer.model,
        common: writer.common,
        program: writer.program.clone(),
        authority: writer.authority.clone(),
        quoin_sources: &lab,
        runtime_permission: Some(&caller),
        workflow: None,
        design_enrollment: None,
        timeout: Duration::from_secs(5),
    };
    let dispatch = |operation: &str| {
        lab.replace(cut.clone());
        crate::runtime::production::dispatch_with_owner_callbacks(
            operation,
            &serde_json::to_value(crate::runtime::assurance_depth::tests::locator(&cut, 3))
                .expect("serialize M70 service locator"),
            &crate::runtime::RuntimeSettings::default(),
            &flow_home.path().join("m02-enrollment.json"),
            None,
            Some(&flow),
            Some(domain.clone()),
            &enrollment,
        )
        .map(|response| response.payload)
    };

    let submitted =
        dispatch("assurance_depth.submit").expect("pend, confirm the Runtime original and submit");
    assert_eq!(
        submitted["result"]["transition"]["row"], "M70-T20-Review-Agreed",
        "{submitted}"
    );
    let disposition: OriginalGroupPermissionDisposition =
        serde_json::from_value(submitted["permission"].clone())
            .expect("the submit retains the Runtime disposition");
    let request: PendSourcePermissionDomain = codec::decode(&disposition.request_bytes)
        .expect("the disposition retains the pended request");
    assert_eq!(request.domain, domain);
    assert_eq!(request.reason, "retirement-captured");
    let custody = caller
        .read_original_group(
            &ReadOriginalGroupPermissionDisposition {
                operation: request.operation,
                domain: request.domain,
            },
            Instant::now() + Duration::from_secs(5),
        )
        .expect("Runtime holds the original the writer submitted against");
    assert_eq!(custody, disposition);

    let replayed = dispatch("assurance_depth.submit").expect("replay the same original");
    assert_eq!(replayed, submitted);

    // A new original against the plan version the first submit consumed.
    crate::ops::assurance_depth::tests::local(&mut cut, "E196", 27, PlanActor::ReviewReader);
    cut.original.issuer = BOARD.into();
    lab.replace(cut.clone());
    let stale = crate::runtime::production::dispatch_with_owner_callbacks(
        "assurance_depth.submit",
        &serde_json::to_value(crate::runtime::assurance_depth::tests::locator(&cut, 3))
            .expect("serialize stale M70 service locator"),
        &crate::runtime::RuntimeSettings::default(),
        &flow_home.path().join("m02-enrollment.json"),
        None,
        Some(&flow),
        Some(domain.clone()),
        &enrollment,
    )
    .expect("a stale plan version is a typed rejection")
    .payload;
    assert_eq!(stale["source"], "M70-T23/current-plan", "{stale}");
}
