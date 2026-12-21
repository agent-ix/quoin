// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Regulation-pack reporting data, keyed by the clause that states each duty.

use super::Regime;

pub(super) struct PackRecord {
    pub regime: Regime,
    pub label: &'static str,
    pub clause: &'static str,
    pub recipient: &'static str,
    pub contents: &'static [&'static str],
    pub deadline: Deadline,
}

#[derive(Clone, Copy)]
pub(super) enum Deadline {
    AwareHours(i64),
    FixDays(i64),
    AfterNotificationMonth,
    TrustAwareHours { ordinary: i64, trust: i64 },
    OnRequest,
    HandledMonth,
    CipAttemptNextDay,
    InformationDays(i64),
}

const CRA_RECIPIENT: &str = "The coordinator CSIRT and ENISA at the same time, through ENISA's single reporting platform (CRA Art 14(1), (3), (7), Art 16)";
const NIS2_RECIPIENT: &str =
    "The national CSIRT or, where applicable, the competent authority (NIS2 Art 23(1))";
const CIP_RECIPIENT: &str = "E-ISAC and, for entities under US jurisdiction, CISA (named NCCIC in the standard) (CIP-008-6 R4)";

const CRA_EXPLOIT_EARLY: &[&str] =
    &["Where applicable, the Member States where the manufacturer knows the product is available"];
const CRA_EXPLOIT_NOTICE: &[&str] = &[
    "General information about the product",
    "The general nature of the exploit and of the vulnerability",
    "Corrective or mitigating measures taken, and those users can take",
    "Where applicable, how sensitive the manufacturer considers the information",
];
const CRA_EXPLOIT_FINAL: &[&str] = &[
    "A description of the vulnerability, with its severity and impact",
    "Where available, information on any malicious actor exploiting it",
    "Details of the security update or other corrective measures made available",
];
const CRA_SEVERE_EARLY: &[&str] = &[
    "At least whether the incident is suspected to be caused by unlawful or malicious acts",
    "Where applicable, the Member States where the product is known to be available",
];
const CRA_SEVERE_NOTICE: &[&str] = &[
    "General information on the nature of the incident",
    "An initial assessment of the incident",
    "Corrective or mitigating measures taken, and those users can take",
    "Where applicable, how sensitive the manufacturer considers the information",
];
const CRA_SEVERE_FINAL: &[&str] = &[
    "A detailed description of the incident, with its severity and impact",
    "The type of threat or root cause likely to have triggered it",
    "Applied and ongoing mitigation measures",
];
const NIS2_EARLY: &[&str] = &[
    "Whether the incident is suspected to be caused by unlawful or malicious acts",
    "Whether it could have a cross-border impact",
];
const NIS2_NOTICE: &[&str] = &[
    "An update of the early warning",
    "An initial assessment, with severity and impact",
    "Indicators of compromise, where available",
];
const NIS2_INTERMEDIATE: &[&str] = &["Relevant status updates, when the CSIRT or authority asks"];
const NIS2_FINAL: &[&str] = &[
    "A detailed description of the incident, with severity and impact",
    "The type of threat or root cause likely to have triggered it",
    "Applied and ongoing mitigation measures",
    "Where applicable, the cross-border impact",
];
const NIS2_HANDLED_FINAL: &[&str] = &[
    "The final report, when the incident was still ongoing when it first fell due; a progress report is due at that first date",
];
const CIP_CONTENTS: &[&str] = &[
    "Functional impact, to the extent known",
    "Attack vector used, to the extent known",
    "Level of intrusion achieved or attempted, to the extent known",
];
const CRA_USER_NOTICE: &[&str] = &[
    "The vulnerability or incident",
    "Risk-mitigation and corrective measures users can deploy",
];

pub(super) const RECORDS: &[PackRecord] = &[
    PackRecord {
        regime: Regime::CraExploitedVulnerability,
        label: "CRA early warning",
        clause: "CRA Art 14(2)(a)",
        recipient: CRA_RECIPIENT,
        contents: CRA_EXPLOIT_EARLY,
        deadline: Deadline::AwareHours(24),
    },
    PackRecord {
        regime: Regime::CraExploitedVulnerability,
        label: "CRA notification",
        clause: "CRA Art 14(2)(b)",
        recipient: CRA_RECIPIENT,
        contents: CRA_EXPLOIT_NOTICE,
        deadline: Deadline::AwareHours(72),
    },
    PackRecord {
        regime: Regime::CraExploitedVulnerability,
        label: "CRA final report",
        clause: "CRA Art 14(2)(c)",
        recipient: CRA_RECIPIENT,
        contents: CRA_EXPLOIT_FINAL,
        deadline: Deadline::FixDays(14),
    },
    PackRecord {
        regime: Regime::CraExploitedVulnerability,
        label: "CRA user notice",
        clause: "CRA Art 14(8)",
        recipient: "The impacted users and, where appropriate, all users; machine-readable where appropriate",
        contents: CRA_USER_NOTICE,
        deadline: Deadline::OnRequest,
    },
    PackRecord {
        regime: Regime::CraSevereIncident,
        label: "CRA early warning",
        clause: "CRA Art 14(4)(a)",
        recipient: CRA_RECIPIENT,
        contents: CRA_SEVERE_EARLY,
        deadline: Deadline::AwareHours(24),
    },
    PackRecord {
        regime: Regime::CraSevereIncident,
        label: "CRA notification",
        clause: "CRA Art 14(4)(b)",
        recipient: CRA_RECIPIENT,
        contents: CRA_SEVERE_NOTICE,
        deadline: Deadline::AwareHours(72),
    },
    PackRecord {
        regime: Regime::CraSevereIncident,
        label: "CRA final report",
        clause: "CRA Art 14(4)(c)",
        recipient: CRA_RECIPIENT,
        contents: CRA_SEVERE_FINAL,
        deadline: Deadline::AfterNotificationMonth,
    },
    PackRecord {
        regime: Regime::CraSevereIncident,
        label: "CRA user notice",
        clause: "CRA Art 14(8)",
        recipient: "The impacted users and, where appropriate, all users; machine-readable where appropriate",
        contents: CRA_USER_NOTICE,
        deadline: Deadline::OnRequest,
    },
    PackRecord {
        regime: Regime::Nis2SignificantIncident,
        label: "NIS2 early warning",
        clause: "NIS2 Art 23(4)(a)",
        recipient: NIS2_RECIPIENT,
        contents: NIS2_EARLY,
        deadline: Deadline::AwareHours(24),
    },
    PackRecord {
        regime: Regime::Nis2SignificantIncident,
        label: "NIS2 notification",
        clause: "NIS2 Art 23(4)(b)",
        recipient: NIS2_RECIPIENT,
        contents: NIS2_NOTICE,
        deadline: Deadline::TrustAwareHours {
            ordinary: 72,
            trust: 24,
        },
    },
    PackRecord {
        regime: Regime::Nis2SignificantIncident,
        label: "NIS2 intermediate report",
        clause: "NIS2 Art 23(4)(c)",
        recipient: NIS2_RECIPIENT,
        contents: NIS2_INTERMEDIATE,
        deadline: Deadline::OnRequest,
    },
    PackRecord {
        regime: Regime::Nis2SignificantIncident,
        label: "NIS2 final report",
        clause: "NIS2 Art 23(4)(d)",
        recipient: NIS2_RECIPIENT,
        contents: NIS2_FINAL,
        deadline: Deadline::AfterNotificationMonth,
    },
    PackRecord {
        regime: Regime::Nis2SignificantIncident,
        label: "NIS2 final report after handling",
        clause: "NIS2 Art 23(4)(e)",
        recipient: NIS2_RECIPIENT,
        contents: NIS2_HANDLED_FINAL,
        deadline: Deadline::HandledMonth,
    },
    PackRecord {
        regime: Regime::Cip008Reportable,
        label: "CIP-008 initial notification",
        clause: "CIP-008-6 R4 Part 4.2",
        recipient: CIP_RECIPIENT,
        contents: CIP_CONTENTS,
        deadline: Deadline::AwareHours(1),
    },
    PackRecord {
        regime: Regime::Cip008Attempt,
        label: "CIP-008 initial notification",
        clause: "CIP-008-6 R4 Part 4.2",
        recipient: CIP_RECIPIENT,
        contents: CIP_CONTENTS,
        deadline: Deadline::CipAttemptNextDay,
    },
    PackRecord {
        regime: Regime::Cip008Reportable,
        label: "CIP-008 update",
        clause: "CIP-008-6 R4 Part 4.3",
        recipient: CIP_RECIPIENT,
        contents: CIP_CONTENTS,
        deadline: Deadline::InformationDays(7),
    },
    PackRecord {
        regime: Regime::Cip008Attempt,
        label: "CIP-008 update",
        clause: "CIP-008-6 R4 Part 4.3",
        recipient: CIP_RECIPIENT,
        contents: CIP_CONTENTS,
        deadline: Deadline::InformationDays(7),
    },
];
