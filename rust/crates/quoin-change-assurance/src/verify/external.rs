// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Verifying external inventory references and the proofs selected for their delta.

use std::collections::BTreeMap;

use ix_trace_rs::implements;

use crate::external::{
    BaselineManifest, BaselineReference, ExternalConfiguration, ItemChange, observation,
};
use crate::ids::ProofId;
use crate::model::outcome::{Check, Outcome, Reason, normalize_reasons, outcome_for_reasons};
use crate::model::receipt::{ExternalVerification, ProofResult};
use crate::verify::input::{RetainedAttestation, VerificationInput};

pub(super) struct ExternalChecks<'a> {
    configuration: &'a ExternalConfiguration,
    record_digest: &'a str,
    candidate: Option<BaselineManifest>,
    by_proof: BTreeMap<&'a ProofId, &'a ItemChange>,
    reasons: Vec<Reason>,
}

impl<'a> ExternalChecks<'a> {
    #[implements("FR-273-AC-2", "FR-273-AC-3", "FR-273-AC-6")]
    pub(super) fn new(
        configuration: &'a ExternalConfiguration,
        input: &'a VerificationInput,
    ) -> Self {
        let mut reasons = Vec::new();
        let mut load = |bytes: Option<&[u8]>, reference: &BaselineReference| match load_manifest(
            bytes, reference,
        ) {
            Ok(manifest) => Some(manifest),
            Err(reason) => {
                reasons.push(reason);
                None
            }
        };
        let prior = load(
            input.external_baselines.prior.as_deref(),
            configuration.prior(),
        );
        let candidate = load(
            input.external_baselines.candidate.as_deref(),
            configuration.candidate(),
        );
        if let Some((prior, candidate)) = prior.as_ref().zip(candidate.as_ref()) {
            reasons.extend(configuration.check_delta(prior, candidate).err());
        }
        let by_proof = configuration
            .changes()
            .iter()
            .map(|item| (item.proof_id(), item))
            .collect();
        Self {
            configuration,
            record_digest: &input.record_digest,
            candidate,
            by_proof,
            reasons,
        }
    }

    #[implements("FR-273-AC-3", "FR-273-AC-4")]
    pub(super) fn check_observation(
        &self,
        proof: &mut ProofResult,
        retained: &[&RetainedAttestation],
    ) {
        let Some(item) = self.by_proof.get(&proof.proof_id) else {
            return;
        };
        let Some(candidate) = &self.candidate else {
            return;
        };
        if proof.outcome != Outcome::Valid {
            return;
        }
        let observation = match retained {
            [pair] => pair.output.as_deref(),
            _ => None,
        };
        let verdict = observation.ok_or(Reason::OutputMissing).and_then(|output| {
            observation::judge(
                output,
                item,
                self.configuration.candidate(),
                self.record_digest,
                candidate.coverage_scope_id(),
            )
        });
        if let Err(reason) = verdict {
            proof.reasons.push(reason);
            proof.reasons = normalize_reasons(&proof.reasons);
            proof.outcome = outcome_for_reasons(&proof.reasons);
        }
    }

    #[implements("FR-273-AC-6")]
    pub(super) fn finish(mut self, proofs: &[ProofResult]) -> ExternalVerification {
        for proof in proofs {
            if self.by_proof.contains_key(&proof.proof_id) {
                self.reasons.extend(proof.reasons.iter().copied());
            }
        }
        let outcome = outcome_for_reasons(&self.reasons);
        ExternalVerification {
            record_digest: self.record_digest.to_owned(),
            prior: self.configuration.prior().clone(),
            candidate: self.configuration.candidate().clone(),
            check: Check::from_reasons(&self.reasons, outcome),
        }
    }
}

fn load_manifest(
    bytes: Option<&[u8]>,
    reference: &BaselineReference,
) -> Result<BaselineManifest, Reason> {
    let bytes = bytes.ok_or(Reason::ExternalBaselineMissing)?;
    let manifest =
        BaselineManifest::from_bytes(bytes).map_err(|_| Reason::ExternalBaselineInvalid)?;
    if manifest.matches_bytes(reference, bytes) {
        Ok(manifest)
    } else {
        Err(Reason::ExternalBaselineMismatch)
    }
}
