// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent IX

use super::*;

use std::{
    collections::BTreeSet,
    env, fs,
    io::Write,
    process::{Command, Stdio},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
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
    postgres::{PostgresStore, SCHEMA_V1},
    provider::{
        Binding, Connection, ConnectionRef, CredentialKind, EnrollmentVerifier, Subject,
        VerifiedAssertion, VerifiedEnrollment, Verifier,
    },
    source_permission_owner::{SourcePermissionOwner, SourcePermissionOwnerBinding},
};
use ix_trace_rs::trace;
use std::num::NonZeroU64;
use uuid::Uuid;

struct PostgresCluster {
    network: String,
    primary: String,
    standby: String,
    port: u16,
    _tls: tempfile::TempDir,
    user: String,
    password: String,
    database: String,
}

struct PostgresEndpoint {
    url: String,
    _cluster: Option<PostgresCluster>,
    root_certificate: Option<Vec<u8>>,
}

impl PostgresEndpoint {
    fn start() -> Self {
        if let Ok(url) = env::var("IX_RUNTIME_TEST_POSTGRES_URL") {
            let root_certificate = env::var_os("IX_RUNTIME_TEST_POSTGRES_CA_CERT").map(|value| {
                let value = value.to_string_lossy();
                let certificate = if value.contains("-----BEGIN CERTIFICATE-----") {
                    value.into_owned().into_bytes()
                } else {
                    fs::read(value.as_ref()).expect("read forwarded PostgreSQL trust certificate")
                };
                certificate
            });
            return Self {
                url,
                _cluster: None,
                root_certificate,
            };
        }
        let cluster = PostgresCluster::start();
        let root_certificate = Some(cluster.certificate());
        let url = cluster.database_url();
        Self {
            url,
            _cluster: Some(cluster),
            root_certificate,
        }
    }
}

impl PostgresCluster {
    fn start() -> Self {
        let suffix = Uuid::new_v4().simple().to_string();
        let suffix = &suffix[..12];
        let network = format!("quoin-i54-{suffix}");
        let primary = format!("quoin-i54-primary-{suffix}");
        let standby = format!("quoin-i54-standby-{suffix}");
        let user = format!("q{suffix}");
        let password = Uuid::new_v4().simple().to_string();
        let replication_user = format!("r{suffix}");
        let replication_password = Uuid::new_v4().simple().to_string();
        let database = format!("q{suffix}");
        let mut cluster = Self {
            network: network.clone(),
            primary: primary.clone(),
            standby: standby.clone(),
            port: 0,
            _tls: tempfile::tempdir().expect("temporary TLS directory"),
            user: user.clone(),
            password,
            database: database.clone(),
        };

        run(&["network", "create", &network]);
        run(&[
            "run",
            "-d",
            "--name",
            &primary,
            "--network",
            &network,
            "--network-alias",
            "quoin-i54-primary",
            "-e",
            &format!("POSTGRES_USER={user}"),
            "-e",
            &format!("POSTGRES_PASSWORD={}", cluster.password),
            "-e",
            &format!("POSTGRES_DB={database}"),
            "-p",
            "127.0.0.1::5432",
            "postgres:17-alpine",
            "-c",
            "wal_level=replica",
            "-c",
            "max_wal_senders=4",
        ]);
        wait_primary(&primary, &user, &database);
        run(&[
            "exec",
            &primary,
            "psql",
            "-v",
            "ON_ERROR_STOP=1",
            "-U",
            &user,
            "-d",
            &database,
            "-c",
            &format!(
                "CREATE ROLE {replication_user} WITH REPLICATION LOGIN PASSWORD '{replication_password}'"
            ),
        ]);
        run(&[
            "create",
            "--name",
            &standby,
            "--network",
            &network,
            "--entrypoint",
            "sleep",
            "postgres:17-alpine",
            "infinity",
        ]);
        run(&["start", &standby]);
        let app_name = format!("quoin_i54_standby_{suffix}");
        run(&[
            "exec",
            "--user",
            "postgres",
            &standby,
            "pg_basebackup",
            "-h",
            "quoin-i54-primary",
            "-D",
            "/var/lib/postgresql/data",
            "-U",
            &replication_user,
            "-d",
            &format!(
                "host=quoin-i54-primary user={replication_user} password={replication_password} application_name={app_name}"
            ),
            "-X",
            "stream",
            "-R",
            "-P",
        ]);
        run(&[
            "exec",
            "--detach",
            "--user",
            "postgres",
            &standby,
            "postgres",
            "-D",
            "/var/lib/postgresql/data",
            "-c",
            "listen_addresses=*",
            "-c",
            "port=5432",
        ]);
        wait_standby_streaming(&primary, &user, &database, &app_name);
        run(&[
            "exec",
            &primary,
            "psql",
            "-v",
            "ON_ERROR_STOP=1",
            "-U",
            &user,
            "-d",
            &database,
            "-c",
            &format!(
                "ALTER SYSTEM SET synchronous_standby_names = 'FIRST 1 ({app_name})'; SELECT pg_reload_conf()"
            ),
        ]);
        wait_standby(&primary, &user, &database, &app_name);
        cluster.port = published_port(&primary);
        cluster.enable_tls();
        cluster.migrate();
        cluster
    }

    fn enable_tls(&mut self) {
        let cert = self._tls.path().join("server.crt");
        let key = self._tls.path().join("server.key");
        let output = Command::new("openssl")
            .args(["req", "-x509", "-nodes", "-newkey", "rsa:2048", "-keyout"])
            .arg(&key)
            .arg("-out")
            .arg(&cert)
            .args([
                "-days",
                "1",
                "-subj",
                "/CN=localhost",
                "-addext",
                "subjectAltName=DNS:localhost,IP:127.0.0.1",
                "-addext",
                "basicConstraints=critical,CA:TRUE",
                "-addext",
                "keyUsage=critical,digitalSignature,keyCertSign,keyEncipherment",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("generate disposable PostgreSQL TLS certificate");
        assert!(
            output.success(),
            "generate disposable PostgreSQL TLS certificate"
        );
        run(&[
            "cp",
            &key.to_string_lossy(),
            &format!("{}:/var/lib/postgresql/server.key", self.primary),
        ]);
        run(&[
            "cp",
            &cert.to_string_lossy(),
            &format!("{}:/var/lib/postgresql/server.crt", self.primary),
        ]);
        run(&[
            "exec",
            "--user",
            "root",
            &self.primary,
            "chown",
            "postgres:postgres",
            "/var/lib/postgresql/server.key",
            "/var/lib/postgresql/server.crt",
        ]);
        run(&[
            "exec",
            "--user",
            "root",
            &self.primary,
            "chmod",
            "600",
            "/var/lib/postgresql/server.key",
        ]);
        run(&[
            "exec",
            "--user",
            "root",
            &self.primary,
            "chmod",
            "644",
            "/var/lib/postgresql/server.crt",
        ]);
        for statement in [
            "ALTER SYSTEM SET ssl = 'on'",
            "ALTER SYSTEM SET ssl_cert_file = '/var/lib/postgresql/server.crt'",
            "ALTER SYSTEM SET ssl_key_file = '/var/lib/postgresql/server.key'",
        ] {
            run(&[
                "exec",
                &self.primary,
                "psql",
                "-v",
                "ON_ERROR_STOP=1",
                "-U",
                &self.user,
                "-d",
                &self.database,
                "-c",
                statement,
            ]);
        }
        run(&["restart", &self.primary]);
        wait_primary(&self.primary, &self.user, &self.database);
        let suffix = self.primary.rsplit('-').next().unwrap();
        wait_standby(
            &self.primary,
            &self.user,
            &self.database,
            &format!("quoin_i54_standby_{suffix}"),
        );
    }

    fn migrate(&self) {
        let mut child = Command::new("docker")
            .args([
                "exec",
                "-i",
                &self.primary,
                "psql",
                "-v",
                "ON_ERROR_STOP=1",
                "-U",
                &self.user,
                "-d",
                &self.database,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start PostgreSQL schema migration");
        child
            .stdin
            .take()
            .expect("migration input")
            .write_all(SCHEMA_V1.as_bytes())
            .expect("send PostgreSQL schema migration");
        assert!(
            child
                .wait()
                .expect("finish PostgreSQL schema migration")
                .success()
        );
    }

    fn database_url(&self) -> String {
        format!(
            "postgresql://{}:{}@localhost:{}/{}?sslmode=require",
            self.user, self.password, self.port, self.database
        )
    }

    fn certificate(&self) -> Vec<u8> {
        fs::read(self._tls.path().join("server.crt")).expect("read generated PostgreSQL trust root")
    }
}

impl Drop for PostgresCluster {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["rm", "-f", &self.standby])
            .status();
        let _ = Command::new("docker")
            .args(["rm", "-f", &self.primary])
            .status();
        let _ = Command::new("docker")
            .args(["network", "rm", &self.network])
            .status();
    }
}

fn run(args: &[&str]) {
    let status = Command::new("docker")
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("run isolated PostgreSQL lab command");
    assert!(status.success(), "isolated PostgreSQL lab command failed");
}

fn wait_primary(container: &str, user: &str, database: &str) {
    for _ in 0..120 {
        if Command::new("docker")
            .args(["exec", container, "pg_isready", "-U", user, "-d", database])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
        {
            return;
        }
        thread::sleep(Duration::from_millis(250));
    }
    panic!("isolated PostgreSQL primary did not become ready");
}

fn wait_standby_streaming(container: &str, user: &str, database: &str, application: &str) {
    wait_replication(container, user, database, application, "async");
}

fn wait_standby(container: &str, user: &str, database: &str, application: &str) {
    wait_replication(container, user, database, application, "sync");
}

fn wait_replication(
    container: &str,
    user: &str,
    database: &str,
    application: &str,
    sync_state: &str,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if Command::new("docker")
            .args([
                "exec", container, "env", "PGCONNECT_TIMEOUT=1", "psql", "-tA", "-w", "-U", user, "-d", database, "-c",
                &format!("SET statement_timeout='1s'; SELECT 1 FROM pg_stat_replication WHERE application_name='{application}' AND sync_state='{sync_state}' AND state='streaming'"),
            ])
            .output()
            .is_ok_and(|output| output.status.success() && output.stdout.ends_with(b"1\n"))
        {
            return;
        }
        thread::sleep(Duration::from_millis(200));
    }
    panic!(
        "isolated PostgreSQL {sync_state} standby did not become ready before the 30-second deadline"
    );
}

fn published_port(container: &str) -> u16 {
    let output = Command::new("docker")
        .args(["port", container, "5432/tcp"])
        .output()
        .expect("read isolated PostgreSQL port");
    assert!(output.status.success(), "read isolated PostgreSQL port");
    String::from_utf8(output.stdout)
        .expect("PostgreSQL port output")
        .trim()
        .rsplit(':')
        .next()
        .and_then(|port| port.parse().ok())
        .expect("published PostgreSQL port number")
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
            unix_now(),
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
    let config = endpoint
        .url
        .parse::<ix_runtime::identity::postgres::PostgresConfig>()
        .expect("parse Runtime owner PostgreSQL URL");
    let mut tls_verifier = ix_runtime::identity::postgres::PostgresTlsVerifier::builder();
    if let Some(root_certificate) = &endpoint.root_certificate {
        tls_verifier.add_root_certificate(
            native_tls::Certificate::from_pem(root_certificate)
                .expect("parse forwarded PostgreSQL trust root"),
        );
    }
    let store = PostgresStore::connect(
        config,
        ix_runtime::identity::postgres::PostgresTlsConnector::new(
            tls_verifier
                .build()
                .expect("build Runtime PostgreSQL verifier"),
        ),
    )
    .expect("connect Runtime owner to trusted PostgreSQL endpoint");
    let authority = Authority::new(store);
    let now = unix_now();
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
    let credential = connection
        .authenticate(tenant, &Binding::Human, &verifier.token, now, &verifier)
        .expect("authenticate generated lab credential");
    let actor = authority
        .sign_in(&credential, unix_now())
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
#[trace("FR-312-AC-6")]
fn m70_writer_consumes_runtime_original_and_recovers_lost_reply() {
    let postgres = PostgresEndpoint::start();
    let (authority, actor) = runtime_actor(&postgres);
    let mut cut = crate::runtime::assurance_depth::tests::candidate();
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
    let mut domain = lab
        .domain(&cut.scope.subject, None)
        .expect("Runtime-enrolled M70 domain");
    domain.membership_rule.subject.issued_id = "whole-source-subject".into();
    let owner = source_owner(&domain);
    let lose_refresh = std::cell::Cell::new(true);
    let refresh = || {
        if lose_refresh.replace(false) {
            Err(ContractError::new(ErrorCode::Unavailable, "lab lost reply"))
        } else {
            Ok(actor.clone())
        }
    };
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

    assert!(dispatch("assurance_depth.submit").is_err());
    let pending = lab.state_json();
    assert_eq!(pending["intents"].as_array().unwrap().len(), 1);
    let request: ix_factory_contracts::permission::PendSourcePermissionDomain =
        serde_json::from_value(pending["intents"][0]["request"].clone()).unwrap();
    let runtime_original = caller
        .read_original_group(
            &ix_factory_contracts::permission::ReadOriginalGroupPermissionDisposition {
                operation: request.operation.clone(),
                domain: request.domain.clone(),
            },
            Instant::now() + Duration::from_secs(5),
        )
        .expect("Runtime committed the original before the lost acknowledgement");
    assert_eq!(runtime_original.operation, request.operation);
    assert_eq!(runtime_original.domain, request.domain);
    let staged_canonical: Vec<u8> =
        serde_json::from_value(pending["intents"][0]["canonical"].clone()).unwrap();
    assert_eq!(runtime_original.request_bytes, staged_canonical);

    let replay = dispatch("assurance_depth.reconcile")
        .expect("same Runtime original replays after lost reply");
    assert_eq!(replay["result"]["transition"]["phase"], "RetirePending");
    let accepted = lab.state_json();
    let original = accepted["history"].as_array().unwrap().last().unwrap();
    assert_eq!(
        original["permission"]["request_bytes"],
        serde_json::to_value(&runtime_original.request_bytes).unwrap()
    );
    assert_eq!(
        original["permission"]["request_bytes"],
        pending["intents"][0]["canonical"]
    );
    assert_eq!(
        original["permission"]["operation"],
        serde_json::to_value(&runtime_original.operation).unwrap()
    );
    assert!(accepted["intents"].as_array().unwrap().is_empty());

    let mut changed = request;
    changed.reason.push_str("-changed");
    assert_eq!(
        caller
            .pend_and_read_original(&changed, Instant::now() + Duration::from_secs(5))
            .expect_err("Runtime must refuse changed bytes for the original operation")
            .code,
        ErrorCode::ConflictingOriginals
    );
}
