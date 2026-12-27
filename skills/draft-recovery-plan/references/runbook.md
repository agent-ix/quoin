# Recovery runbook tables

Start with a new `runbook` record. Keep the ordinary `Steps` section and the `Restore Order` table (`Order | System`). The order is a proposal derived from the source dependencies. Leave it out while any dependency needed for the order is unresolved.

Keep `plan_form: recovery_draft`. This form checks the details you supply and allows gaps in target, step, owner, stand-in and startup-authority links. Carry those gaps as questions. An owner can prepare the complete `recovery_plan` form once the sources supply all required links. For strict validation, use the Operational module at commit `0675ff1a7b5fee706da4483ddc6a31cdb1ae6294` or a version that contains this form.

- Give the new draft its own `version`. For each sourced recovery target the plan proposes to meet, add a frontmatter `plans_for` relationship to its `recovery_target`. Ask the service owner to resolve competing targets before linking either one.
- Use `Recovery Steps` with `Order | System | Owner | Stand-in | Expected Minutes | Check`. Keep the `System` link and order aligned with `Restore Order`. The system must be a governed asset. Owner and stand-in are existing principals, positions, teams, or organizational units. Copy expected minutes or a check only when the source actually identifies them. Add a row when all its values are sourced and represent the step. Keep partial facts with their locators and ask the recovery lead for missing fields.
- Use `Recovery Authorization` with `Authorized By | Start Condition`. Link the named actor as an existing principal, position, team, or organizational unit. Cite the exact condition from its source. Ask the service owner when either is missing or ambiguous. A planned operator or a record owner does not establish startup authorization.
- For completed rows, add the corresponding frontmatter relationships. Use `recovery_step_for` for the system, `step_owned_by` for the owner, `step_stand_in_by` for the stand-in, and `authorized_to_start` for the authorized actor.
- Keep `Approval` and the `approved_by` relationship absent from the draft. Its fields are `Approved By | Approved Version | Approved At`. A person records approval for the exact plan version after reviewing that version. A signature or approval of an older plan stays with its historic version.

In the source ledger, identify the table, system or authorization row, field and source locator for each copied value. Keep questions when a required cell is unconfirmed. Run strict validation with the template module and retain the output together with the source ledger.
