# Client intake

Use only the provided records or exports. Reuse the existing connector workflows for retrieving provider records, with access configured by the client. Work with the retained outputs for drafting. Keep vendor IDs, instance identity, record revisions and exact item links. A display name, IP address or similar label is insufficient to match two systems.

## Map the source records

- Write a `governed_asset` for each source-identified system in the service's scope, using the installed Governance template. Use `depends_on` for a stated recovery dependency and `runs_on` for a stated host. Preserve declared placement, owners and IDs. A connection, co-location or shared backup does not imply a dependency.
- Use the installed Operational templates for `recovery_target` and `backup`. Write `target_for`, `set_by` and `backs_up` in those records' frontmatter `relationships`. A target needs the source limits, interval and setter. A complete backup record needs its covered system, location, frequency, retention, and key reference and custody. Copy only an identifier for a key, never key material. Record a check date and result only if both are actually supplied. Cite an exact source for a unit conversion. Ask the owner to confirm values whose units or meaning are unclear.
- If a required field is unknown, keep the incomplete facts in the draft's source ledger and hand the missing field to the responsible role. Create a typed target or backup when its required fields can be sourced. A design target is not a measured outcome.
- For a prior plan, visit every heading, table and attachment. Cite the file revision and page, heading or row. Map only current, unambiguous statements. Keep superseded procedures, historical approval, unresolved differences and sections you cannot place in the intake questions with the original location. Avoid turning plan instructions into evidence that they were performed.

## Preserve original locators

Add a `## Draft Sources` table with columns `Field | Source` to newly transcribed records. Use exact frontmatter keys, or the literal section heading for a body field. For a relationship use `relationships / VERB / TARGET-AS-WRITTEN`. Each field should name one locator, for example `asset-list.csv#row-6:asset_kind` or `old-plan.pdf#page=4` followed by a section name. For an existing import, keep its original metadata. The ServiceNow record carries the item URL and revision in `## Source data`; Claroty and Nozomi records carry them in the introductory `Source item` and `Source snapshot revision` lines. The draft keeps the local record link and these imported references.

Add a `## Recovery Intake Questions` table with columns `Role | Question | Source` for missing data, conflicts and unplaced material. Route a scope or topology question to the architecture owner, targets to the service owner, and backup settings or dates to the backup owner. Keep the source locator with the question. The draft runbook lists these along with the gaps found by the recovery query.
