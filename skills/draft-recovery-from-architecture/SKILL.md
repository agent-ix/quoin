---
name: draft-recovery-from-architecture
description: Draft a recovery runbook for one service from its architecture specification. Use the declared systems, dependency and deployment relationships, and recovery targets to propose a source-linked restore order and open questions for the owner.
---

# Draft recovery from architecture

1. Select the service's `governed_asset` by its record ID or `ix://` address. Collect the local architecture and operational records that cover it, including source revisions. Resolve ambiguities with the architecture owner.
2. Run `quoin recovery SERVICE --draft --repo ORG/NAME=DIR`. Repeat `--repo` for member roots and `--module` for the exact Governance, Operational and other required modules. The draft covers the service, systems that rely on it, and what those systems need. Review that scope against the source before using the proposed order.
3. Read the draft's source values and questions. Check each system, connection, host, layout value and recovery target against its field or relationship at the linked record. Keep a stated connection separate from a recovery dependency. For a host recorded as an infrastructure resource, ask which governed recovery system represents it before proposing an order. Ask the architecture owner about a missing or unresolved dependency. Ask the service owner for missing limits or the person who set them.
4. Write the unsigned output in the operational recovery runbook template. Use the supplied order if it is present. Follow the [recovery runbook tables](../draft-recovery-plan/references/runbook.md) and carry over the source ledger and questions. If only the ordinary runbook is available, give the owner a preliminary draft and identify the missing recovery template.
5. Run `quire validate --okf --strict --repo ORG/NAME=DIR` for the draft and all linked source members, with the exact module roots. Rerun the recovery query to check the proposed order. Describe any remaining findings alongside the open questions. The draft does not grant approval or authorization to execute.
