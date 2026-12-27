---
name: draft-recovery-plan
description: Draft a recovery plan for one service from a client's asset list, imported CMDB and OT inventory records, backup settings, or an earlier recovery document. Use when the operator needs a sourced first restore order and questions for the service owner.
---

# Draft a recovery plan

Take one service, the supplied source files, and a scratch destination. Ask for the service identifier if the sources name several candidates. Keep the source files and any signed plan intact. Write an unsigned draft for the service owner.

1. Read the supplied sources with their stable identity and revision. Use the `governed_asset` records already produced by the ServiceNow CMDB, Claroty and Nozomi inventory imports. Keep their original item links. For an asset list, backup settings, or a prior plan document, follow [client intake](references/intake.md).
2. Match systems across the sources by an explicit identifier or supplied crosswalk. If two sources disagree, preserve both locations in a question for the responsible role. Leave the disputed field out of the draft. Keep unknown relationship targets as reported gaps and ask the architecture owner to identify them.
3. Run `quoin recovery SERVICE --draft --repo ORG/NAME=DIR` against the selected working copies. Repeat `--repo` for source members and `--module` for the exact module roots. Use the output's restore order and questions. A missing order means the dependencies need repair or clarification.
4. Save the Markdown as a new plan draft. Use the operational module's recovery runbook template for step ownership, stand-ins, expected minutes, checks and activation conditions. Keep every source link and carry forward unanswered questions. If the installed module has only the ordinary runbook, retain a preliminary draft and name the missing recovery template in the handoff.
5. Run Quire strict validation over the draft and the source records it links to. Use `quire validate --okf --strict --repo ORG/NAME=DIR` for named members, with the same explicit module roots. Run the recovery query against those same records. Read the findings, correct drafting mistakes with the source alongside, and rerun both checks. Leave genuine source gaps as role-owned questions. Report any check still open.
6. Give the owner the draft, the ordered systems, the source ledger, the open questions and the validation result. Treat source approvals as facts about earlier plans only. The owner approves the new version separately.

For practice, use the [fictional North Reach Wind inputs](assets/north-reach-wind/README.md).
